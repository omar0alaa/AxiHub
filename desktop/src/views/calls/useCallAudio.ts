/** Call sound on this PC (the phone line), kept current from the shell: its state, and starting it when asked. */
import { useEffect, useState } from "react";
import type { CallAudioView, ShellApi } from "../../api/shell";

export function useCallAudio(shell: ShellApi, start = false): CallAudioView | null {
  const [view, setView] = useState<CallAudioView | null>(null);
  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    void shell.onCallAudio((v) => setView(v)).then((u) => (gone ? u() : (off = u)));
    void shell
      .callAudioState()
      .then((v) => !gone && setView(v))
      .catch(() => {});
    // The setup card is on screen: the phone-line part starts (a no-op when it runs).
    if (start) void shell.callAudioStart().catch(() => {});
    return () => {
      gone = true;
      off?.();
    };
  }, [shell, start]);
  return view;
}
