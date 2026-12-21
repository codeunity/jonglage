"""A two-client federated averaging demonstration using generated numbers only."""
import numpy as np
from scipy.special import expit


def simulate(seed=73, rounds=25):
    rng = np.random.default_rng(seed)

    def generated(size, offset):
        x = rng.normal(size=(size, 3)) + offset
        y = (x @ [1.4, -2., .8] + rng.normal(size=size) > 0).astype(float)
        return x, y

    clients = [generated(120, -.5), generated(240, .5)]
    x_test, y_test = generated(800, 0)
    weights = np.zeros(3)
    for _ in range(rounds):
        updates = []
        for x, y in clients:
            local = weights.copy()
            for _ in range(3):
                local -= .15 * x.T @ (expit(x @ local) - y) / len(y)
            updates.append(local)
        weights = np.average(updates, axis=0, weights=[len(y) for _, y in clients])
    return float(np.mean((x_test @ weights >= 0) == y_test))


if __name__ == "__main__":
    print(f"Two simulated devices on synthetic data. Held-out accuracy {simulate():.1%}.")
    print("No files or network. Real parameter updates can reveal information about their training data.")
