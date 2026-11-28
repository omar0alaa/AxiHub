/**
 * First run (desktop-more.md "First run"): the desk holds only this PC and the empty footprint, drawn in the
 * accent because it is the next step. Two actions: Add your phone, and where to get AxiHub for Android.
 */
import { useLayoutEffect, useRef, useState } from "react";
import { useNav } from "../../app/nav";
import { enterParts } from "../../motion/spring";
import { useHubContext } from "../../state/hub";
import { useDesk } from "../../tabletop/useDesk";
import { Btn } from "../../ui/controls";
import { Dialog } from "../../ui/Dialog";
import { DeskScene } from "../home/Home";

export const RELEASES_URL = "https://github.com/omar0alaa/AxiHub/releases";

export function FirstRunPage() {
  const { go } = useNav();
  const { shell } = useHubContext();
  const desk = useDesk();
  const [getApp, setGetApp] = useState(false);
  const hello = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (hello.current) enterParts(hello.current.children as unknown as Iterable<HTMLElement>, 40, 35, 12);
  }, []);
  return (
    <section className="page fr" aria-labelledby="fr-h">
      <div className="fr-hello" ref={hello}>
        <h1 id="fr-h">Your devices, on one desk</h1>
        <p>
          AxiHub lets this PC work with your phone, tablet and other computers as one: copy on one and paste on another, read your phone’s notifications here, see and use its screen, and drop files onto any device. They talk to each other directly, with <b>no account and no server</b>.
        </p>
        <div className="actrow">
          <Btn kind="primary" size="lg" icon="plus" onClick={() => go({ view: "pair" })}>
            Add your phone
          </Btn>
          <Btn size="lg" icon="phone" onClick={() => setGetApp(true)}>
            Get AxiHub for Android
          </Btn>
        </div>
      </div>
      <DeskScene desk={desk} firstRun />
      <Dialog
        open={getApp}
        title="Get AxiHub on your phone"
        onEscape={() => setGetApp(false)}
        actions={
          <>
            <Btn onClick={() => void shell.openLink(RELEASES_URL).catch(() => {})}>Open the download page</Btn>
            <Btn
              kind="primary"
              onClick={() => {
                setGetApp(false);
                go({ view: "pair" });
              }}
            >
              Show the code
            </Btn>
          </>
        }
      >
        <p>
          On the phone, open <b>github.com/omar0alaa/AxiHub/releases</b> and install the Android app. It isn’t in the Play Store, so Android asks you once to allow installing it.
        </p>
        <p>
          Then open it and tap <b>Add a device</b>: it scans the code this PC shows.
        </p>
      </Dialog>
    </section>
  );
}
