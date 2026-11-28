/**
 * Settings › Files and links › Folders your devices can open (spec/phase3.md 5.10): the folders the core's built-in
 * provider serves (`StorageSettings.shared_folders`). Each can let devices add files or not; the received-files
 * folder is always shared. Adding goes through the folder picker; nothing else on this PC is visible to devices.
 */
import { errorMessage, type SharedFolder } from "../../api/contract";
import { folderId, folderName } from "../../lib/files";
import { useHub, useHubContext } from "../../state/hub";
import { Btn, IBtn, SRow, Switch } from "../../ui/controls";
import { Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";
import { useRun } from "../../ui/useRun";

/** The received-files folder: always shared (the core's default share). */
const RECEIVED = "received";

export function SharedFolders() {
  const { api, store, shell } = useHubContext();
  const settings = useHub((s) => s.storageSettings);
  const toast = useToast();
  const { busy, run } = useRun();
  if (!settings) return null;
  const folders = settings.shared_folders;
  const save = (next: SharedFolder[], what: string) => run(what, "Couldn’t change the shared folders", async () => store.setStorageSettings(await api.update_storage_settings({ shared_folders: next })));
  const add = async () => {
    try {
      const path = await shell.pickFolder(null, "Choose a folder your devices can open");
      if (!path) return;
      if (folders.some((f) => f.path.toLowerCase() === path.toLowerCase())) return;
      const name = folderName(path);
      await save([...folders, { id: folderId(name, folders), name, path, writable: false }], "add");
    } catch (err) {
      toast({ bad: true, icon: "warn", title: "Couldn’t add the folder", text: errorMessage(err) });
    }
  };
  return (
    <SRow title="Folders your devices can open" desc="Your phone and tablet can look in these folders and copy from them. Nothing else on this PC is visible to them." stack>
      <div className="shf">
        {folders.map((f) => (
          <div className="shf-row" key={f.id}>
            <span className="well">
              <Icon name="folder" size={18} />
              <span className="wb">
                <b>{f.name}</b>
                <small title={f.path}>{f.path}</small>
              </span>
            </span>
            <span className="swl">
              Can add files
              <Switch on={f.writable} label={`Your devices can add files to ${f.name}`} disabled={!!busy} onChange={(v) => void save(folders.map((x) => (x.id === f.id ? { ...x, writable: v } : x)), f.id)} />
            </span>
            {f.id === RECEIVED ? (
              <span style={{ width: 40 }} aria-hidden="true" />
            ) : (
              <IBtn
                icon="x"
                size={18}
                label={`Stop sharing ${f.name}`}
                title="Stop sharing"
                disabled={!!busy}
                onClick={() =>
                  void save(
                    folders.filter((x) => x.id !== f.id),
                    `rm-${f.id}`,
                  ).then((ok) => ok && toast({ icon: "folder", title: `${f.name} is no longer shared`, text: "Your devices can’t open it from now on.", timeout: 4000 }))
                }
              />
            )}
          </div>
        ))}
      </div>
      <Btn size="sm" icon="plus" busy={busy === "add"} onClick={() => void add()}>
        Add a folder…
      </Btn>
    </SRow>
  );
}
