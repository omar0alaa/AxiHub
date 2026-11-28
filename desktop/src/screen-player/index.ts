// The live-screen player: framework-free, independent of the app's React components.
//
//   import { ScreenPlayer, startLiveScreen } from "../screen-player";
//   const { url } = await startLiveScreen(deviceId, "full");
//   const player = new ScreenPlayer({ canvas, url, onStatus, onStats });
//   player.start();
//   ...
//   player.destroy();
//
// See the desktop README ("Live screens") for the full API.

export { ScreenPlayer } from "./player";
export type { DrawnFrame, PlayerState, PlayerStatus, PlayerStats, ScreenPlayerOptions, Summary } from "./player";
export { probeDecodeSupport, webCodecsAvailable } from "./decoder";
export { audioDecodingAvailable } from "./audio";
export type { AudioStats } from "./audio";
export type { Acceleration, Bitstream, DecodeSupport } from "./decoder";
export type { DeviceAction, InputMessage, InputMode, StreamView } from "./wire";
export { startLiveScreen, stopLiveScreen, listLiveScreens, onLiveScreensChanged } from "./shell";
export type { LiveOptions, LiveProfile, LiveStart } from "./shell";
