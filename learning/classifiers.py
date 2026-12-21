"""Small, deterministic estimators with a data-only native export."""
import hashlib
import json
import os
from pathlib import Path
import subprocess

import numpy as np
from sklearn.ensemble import GradientBoostingClassifier
from sklearn.linear_model import LogisticRegression
from sklearn.neural_network import MLPClassifier
from sklearn.preprocessing import StandardScaler


def native(args, data=None):
    if exe := os.environ.get("JONGLAGE_EXE"):
        binary = Path(exe)
    else:
        root = Path(__file__).resolve().parents[1]
        name = "jonglage.exe" if os.name == "nt" else "jonglage"
        binary = next((p / name for p in (root / "target/native/release", root / "target/release")
                       if (p / name).is_file()), None)
    if not binary or not binary.is_file():
        raise ValueError("Build the current native release or set JONGLAGE_EXE first")
    result = subprocess.run([binary, *args], input=data, capture_output=True, timeout=300,
                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    if result.returncode:
        raise ValueError(result.stderr.decode(errors="replace")[:400] or "Native replay failed")
    return json.loads(result.stdout)


def export(path, model=None):
    trace = native(["--learning-export", path] + (["--model", model] if model else []))
    if trace["version"] != 1 or trace["duration"] is None:
        raise ValueError("Close the version 1 recording before teaching")
    return trace


def check_logits(path, x):
    if not len(x):
        return np.array([])
    return np.concatenate([native(["--learning-check", path], json.dumps(batch.tolist(),
                            allow_nan=False).encode()) for batch in np.array_split(x, 1 + len(x) // 2000)])


def envelope(features, classifier):
    return dict(version=1, featureHash=hashlib.sha256(features.encode()).hexdigest(),
                classifier=classifier)


def _tree(estimator, rate):
    tree = estimator.tree_
    nodes = []
    for i in range(tree.node_count):
        nodes.append(dict(feature=max(0, int(tree.feature[i])), threshold=float(tree.threshold[i]),
                          left=max(0, int(tree.children_left[i])), right=max(0, int(tree.children_right[i])),
                          value=rate * float(tree.value[i, 0, 0])))
    return nodes


def variants(x, y, features):
    names = features.split(",")
    if len(names) != x.shape[1] or set(np.unique(y)) != {0, 1} or not np.isfinite(x).all():
        raise ValueError("Review both counted and uncounted Team contacts before training")
    for margin, width in ((-.5, 9), (.5, 9), (0, 7), (0, 11)):
        data = dict(kind="margin", margin=margin, width=width)
        views, same, changed, travel, tracked, wide, compact = (
            x[:, names.index(name)] for name in
            ("views", "same", "changed", "passWidth", "tracked", "wide", "compact"))
        measured = (travel >= width) & ((tracked >= 2) | ((same < 4) & ((views >= 3) |
                   (changed >= 1))) | ((travel >= 14) & (wide >= 2)))
        logits = np.where((compact == 0) & ((changed > same + margin) | measured), 1., -1.)
        yield f"Margin {margin:+g}, width {width}", envelope(features, data), logits

    scale = StandardScaler().fit(x)
    z = scale.transform(x)
    logistic = LogisticRegression(alpha=4., max_iter=500).fit(z, y)
    common = dict(kind="dense", mean=scale.mean_.tolist(), scale=scale.scale_.tolist())
    data = dict(common, weights=logistic.coef_.tolist(), bias=logistic.intercept_.tolist(),
                output=[], intercept=0.)
    yield "Logistic", envelope(features, data), logistic.decision_function(z)

    gb = GradientBoostingClassifier(init="zero", n_estimators=48, learning_rate=.075,
                                    max_depth=2, min_samples_leaf=4, random_state=23).fit(x, y)
    trees = [_tree(estimator, gb.learning_rate) for estimator in gb.estimators_[:, 0]]
    yield "Gradient boosting", envelope(features, dict(kind="boosted", trees=trees)), gb.decision_function(x)

    net = MLPClassifier(hidden_layer_sizes=(12,), activation="relu", solver="lbfgs",
                        alpha=2., max_iter=2000, tol=1e-3, random_state=23).fit(z, y)
    data = dict(common, weights=net.coefs_[0].T.tolist(), bias=net.intercepts_[0].tolist(),
                output=net.coefs_[1][:, 0].tolist(), intercept=float(net.intercepts_[1][0]))
    logits = np.maximum(0., z @ net.coefs_[0] + net.intercepts_[0]) @ net.coefs_[1] + net.intercepts_[1]
    if not np.allclose(net.predict_proba(z)[:, 1], 1 / (1 + np.exp(-np.clip(logits[:, 0], -700, 700)))):
        raise ValueError("Unexpected neural network output format")
    yield "Trajectory network", envelope(features, data), logits[:, 0]
