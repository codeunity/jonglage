import { FilesetResolver, PoseLandmarker } from './mediapipe/vision_bundle.mjs'

export async function loadModel(delegate = 'CPU') {
  const files = await FilesetResolver.forVisionTasks('/mediapipe')
  return PoseLandmarker.createFromOptions(files, {
    baseOptions: {
      modelAssetPath: '/mediapipe/pose_landmarker_lite.task',
      delegate
    },
    // Detect each frame afresh. Player association is handled independently
    // of detection order and doesn't depend on a particular video orientation.
    runningMode: 'IMAGE',
    // Both delegates see the same search budget. A phone seeing one player
    // now must still be able to acquire the others as they enter the frame.
    numPoses: 6,
    // Keep smaller, more distant candidates, then verify pose presence with
    // the landmark model before admitting a player.
    minPoseDetectionConfidence: .15,
    minPosePresenceConfidence: .45,
    outputSegmentationMasks: false
  })
}
