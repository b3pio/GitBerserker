import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { toast } from "sonner";
import { CopyIcon, KeyRoundIcon, RefreshCwIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { api, errorMessage } from "@/lib/api";
import { profileOp, setSetting, useProfile } from "@/lib/settings";

const copy = async (text: string, what: string) => {
  await writeText(text);
  toast.success(`Copied the ${what}`);
};

/** Public half of the profile's SSH key, and a generator for a new ed25519 pair. */
export function SshKeyPanel() {
  const profile = useProfile();
  const keyPath = profile?.ssh.privateKey ?? "";
  const pub = useQuery({ queryKey: ["ssh-public", keyPath], queryFn: () => api.sshPublicKey(keyPath), enabled: !!keyPath, retry: false });
  const [path, setPath] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [busy, setBusy] = useState(false);
  if (!profile) return null;
  const home = "~/.ssh/id_ed25519_gitberserker";

  const generate = async () => {
    setBusy(true);
    try {
      const made = await api.sshKeygen(path.trim() || home, profile.userEmail || profile.name, passphrase);
      await setSetting("profile", "ssh", { useAgent: false, privateKey: made.path });
      setPassphrase("");
      await writeText(made.publicKey);
      toast.success("New SSH key made and selected", { description: "Its public key is on the clipboard; add it to your git host." });
    } catch (e) {
      toast.error("No key was made", { description: errorMessage(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="mt-4 grid gap-4">
      {keyPath && (
        <section className="grid gap-1.5">
          <div className="font-medium">Public key</div>
          {pub.data ? (
            <div className="flex items-start gap-2">
              <code className="min-w-0 flex-1 rounded-md border bg-panel px-2 py-1.5 font-mono text-[11.5px] break-all">{pub.data}</code>
              <Button size="sm" variant="outline" onClick={() => copy(pub.data!, "public key")}>
                <CopyIcon /> Copy
              </Button>
            </div>
          ) : (
            <p className="text-[12px] text-muted-foreground">{pub.isLoading ? "Reading…" : pub.error ? errorMessage(pub.error) : ""}</p>
          )}
        </section>
      )}
      <section className="grid gap-2 rounded-lg border border-dashed p-3">
        <div className="font-medium">Make a new key</div>
        <p className="text-[12px] text-muted-foreground">An ed25519 pair from ssh-keygen. It becomes the profile's key and its public half is copied for you to add to your git host.</p>
        <div className="flex flex-wrap items-center gap-2">
          <Input className="min-w-64 flex-1 font-mono" placeholder={home} value={path} onChange={(e) => setPath(e.target.value)} />
          <Input className="w-48" type="password" placeholder="Passphrase (optional)" value={passphrase} onChange={(e) => setPassphrase(e.target.value)} />
          <Button disabled={busy} onClick={generate}>
            <KeyRoundIcon /> {busy ? "Making…" : "Make key"}
          </Button>
        </div>
      </section>
    </div>
  );
}

const day = (secs: number | null) => (secs ? new Date(secs * 1000).toLocaleDateString() : "never");

/** OpenPGP keys from gpg for the profile's signing key, with copy and generate. */
export function SigningKeyPanel() {
  const profile = useProfile();
  const format = profile?.signing.format ?? "";
  const keys = useQuery({ queryKey: ["gpg-keys", profile?.signing.gpgProgram ?? ""], queryFn: api.gpgKeys, enabled: format !== "ssh", retry: false });
  const [busy, setBusy] = useState(false);
  if (!profile || format === "ssh") return null;
  const current = profile.signingKey ?? "";
  const list = keys.data ?? [];
  const known = list.some((k) => k.id === current || k.fingerprint === current);

  const generate = async () => {
    setBusy(true);
    try {
      const k = await api.gpgGenerate();
      toast.success(`Made key ${k.id}`, { description: "gpg asked for its passphrase; it signs from now on when signing is on." });
      await keys.refetch();
    } catch (e) {
      toast.error("No key was made", { description: errorMessage(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="mt-4 grid gap-2">
      <div className="font-medium">OpenPGP signing key</div>
      {keys.error ? (
        <p className="text-[12px] text-del">{errorMessage(keys.error).replace(/\.?$/, ".")} Install GnuPG (Gpg4win), or set the GPG program above.</p>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          <NativeSelect className="min-w-80" value={known || !current ? current : "__other"} onChange={(e) => profileOp({ kind: "update", id: profile.id, signingKey: e.target.value === "__other" ? current : e.target.value })}>
            <NativeSelectOption value="">None (git config decides)</NativeSelectOption>
            {list.map((k) => (
              <NativeSelectOption key={k.fingerprint || k.id} value={k.id}>
                {k.uid || k.id} · {k.id} · expires {day(k.expires)}
              </NativeSelectOption>
            ))}
            {current && !known && <NativeSelectOption value="__other">{current} (not in gpg)</NativeSelectOption>}
          </NativeSelect>
          <Button size="icon-sm" variant="ghost" title="Reload keys" onClick={() => keys.refetch()}>
            <RefreshCwIcon className={keys.isFetching ? "animate-spin" : undefined} />
          </Button>
          <Button
            size="sm"
            variant="outline"
            disabled={!current}
            onClick={async () => {
              try {
                await copy(await api.gpgPublicKey(current), "public key");
              } catch (e) {
                toast.error("Could not export the key", { description: errorMessage(e) });
              }
            }}
          >
            <CopyIcon /> Copy public key
          </Button>
        </div>
      )}
      <div className="flex items-center gap-2">
        <Button size="sm" variant="outline" disabled={busy || !profile.userName || !profile.userEmail} onClick={generate} title={!profile.userName || !profile.userEmail ? "Give the profile an author name and email first" : undefined}>
          <KeyRoundIcon /> {busy ? "Waiting for gpg…" : "Make a new key"}
        </Button>
        <span className="text-[11.5px] text-muted-foreground">
          {profile.userName && profile.userEmail ? `RSA 4096, valid two years, for ${profile.userName} <${profile.userEmail}>. gpg asks for its passphrase.` : "Give this profile an author name and email under Profiles first."}
        </span>
      </div>
    </section>
  );
}
