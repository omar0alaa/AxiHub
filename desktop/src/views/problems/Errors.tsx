/**
 * Every problem on one page (desktop-more.md "Problems", a review page for the team): each case with its
 * context in a sentence and the problem as it appears. Reached from the mock's menu.
 */
import { useNav } from "../../app/nav";
import { Device } from "../../tabletop/Device";
import { Face } from "../../tabletop/Face";
import { fitK, measure } from "../../tabletop/models";
import { useDesk } from "../../tabletop/useDesk";
import { Btn } from "../../ui/controls";
import { Icon } from "../../ui/icons";

function Case({ title, ctx, children }: { title: string; ctx: string; children: React.ReactNode }) {
  return (
    <section className="ecase">
      <h2>{title}</h2>
      <p>{ctx}</p>
      {children}
    </section>
  );
}

function PairFail({ t, b }: { t: string; b: string }) {
  return (
    <div className="dialog">
      <h3 style={{ fontSize: "var(--t-title)", lineHeight: 1.2, fontWeight: 700 }}>{t}</h3>
      <p>{b}</p>
      <div className="actrow">
        <Btn tabIndex={-1}>Close</Btn>
        <Btn kind="primary" tabIndex={-1}>
          Start again
        </Btn>
      </div>
    </div>
  );
}

export function ErrorsPage() {
  const { back } = useNav();
  const desk = useDesk();
  const phone = desk.devices.find((d) => d.kind === "phone") ?? null;
  return (
    <section className="page mp" aria-labelledby="er-h">
      <div className="mp-wrap">
        <header className="mp-head">
          <div className="tt">
            <button className="backlink" type="button" onClick={back}>
              <Icon name="back" size={18} />
              All devices
            </button>
            <h1 className="h-display" id="er-h">
              When something goes wrong
            </h1>
            <p className="mp-sub">Each problem in plain words, where it happens, with the one action that helps.</p>
          </div>
        </header>
        <div className="egrid">
          <Case title="AxiHub couldn’t start" ctx="A full page instead of the desk, because nothing else can work.">
            <div className="probcard">
              <span className="ico">
                <Icon name="warn" size={22} />
              </span>
              <h3>AxiHub couldn’t start</h3>
              <p>Another app on this PC may be using the connection AxiHub needs, or the firewall is blocking it.</p>
              <div className="actrow">
                <Btn kind="primary" icon="refresh" tabIndex={-1}>
                  Try again
                </Btn>
              </div>
            </div>
          </Case>
          <Case title="The screen tools couldn’t download" ctx="Beside the phone on its page, where its screen would appear.">
            <div className="stagebox">
              {phone
                ? (() => {
                    const k = fitK(phone, 90, 170);
                    const g = measure(phone, k);
                    return <Device device={phone} k={k} face={<Face d={phone} data={desk.face(phone.id)} ctx={{}} glass={{ w: g.screen.w, h: g.screen.h }} />} />;
                  })()
                : null}
              <div className="probcard">
                <span className="ico">
                  <Icon name="warn" size={22} />
                </span>
                <h3>Couldn’t get the screen tools</h3>
                <p>To show the phone’s screen, AxiHub needs a one-time download of about 11 MB. It stopped because this PC is offline.</p>
                <div className="actrow">
                  <Btn kind="primary" icon="refresh" tabIndex={-1}>
                    Try again
                  </Btn>
                </div>
              </div>
            </div>
          </Case>
          <Case title="A file didn’t arrive" ctx="A toast that stays until you act, with the reason and Retry.">
            <div className="toast bad">
              <span className="ti">
                <Icon name="warn" size={20} />
              </span>
              <div className="tx">
                <b>Couldn’t send Rules.mp4 to MatePad tablet</b>
                <span className="wrap">The connection dropped at 63%. MatePad tablet is still awake.</span>
              </div>
              <span className="acts2">
                <Btn size="sm" kind="primary" tabIndex={-1}>
                  Retry
                </Btn>
              </span>
            </div>
          </Case>
          <Case title="The screen stopped" ctx="Inside the glass, over its last picture: the reason, the next try, Try now.">
            <div className="probcard">
              <h3>The screen stopped</h3>
              <p>Pixel phone stopped answering. Trying again in 4 s; after three tries, “Couldn’t get the screen back” with Try again.</p>
            </div>
          </Case>
          <Case title="Pairing: the code expired" ctx="Codes last a short while; the dialog replaces the code.">
            <PairFail t="The code expired" b="Codes last a short while. Start again and compare the new code on both devices." />
          </Case>
          <Case title="Pairing: the other device said no" ctx="Someone declined on the other device.">
            <PairFail t="Work laptop said no" b="Someone chose They don’t match or Decline on it. If that was a mistake, start again." />
          </Case>
          <Case title="Pairing: the device went away" ctx="It slept or left the network mid-way.">
            <PairFail t="Couldn’t reach Work laptop" b="It may have gone to sleep or left the network. Wake it, keep AxiHub open on it, and try again." />
          </Case>
          <Case title="Nothing found on the network" ctx="After 20 seconds of looking, Add a device explains the three usual reasons.">
            <div className="probcard">
              <h3>Nothing found yet</h3>
              <p>Is AxiHub open on it? Same Wi-Fi? The firewall may be blocking AxiHub on this network.</p>
            </div>
          </Case>
        </div>
      </div>
    </section>
  );
}
