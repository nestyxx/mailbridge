import { Fragment, useEffect, useRef, useState, type CSSProperties } from "react";
import { appeler } from "./api";
import { Icone } from "./icone";
import type { AccountView, CheckResult, ListenerStatus, MessageRecord, Profile, ProfileSecrets, SmtpSecurity, TransportConfig } from "./types";
import { AvisBox, BoutonCopier, Champ, CopyBadge, DistributionBadge, Groupe, ilYA, messageErreur, Titre, TransportBadge, usePolling, type Avis } from "./ui";

const NOUVEAU: Profile = {
  id: "",
  name: "",
  smtp_login: "",
  transport: { kind: "brevo", smtp_login: "", smtp_secret_ref: "", api_secret_ref: null },
  sender_email: "",
  sender_name: null,
  copy: null,
  enabled: true,
  force_sender: false,
  bcc: [],
  daily_limit: null,
};

/** Points de départ proposés par « Nouveau profil » : chacun pré-remplit le formulaire, rien n'est enregistré avant la validation. */
interface Modele {
  id: string;
  titre: string;
  texte: string;
  icone: string;
  kind: TransportConfig["kind"];
  valeurs: Partial<Profile>;
}
const MODELES: Modele[] = [
  { id: "sage", titre: "Sage 50", texte: "Factures, devis et relances envoyés depuis Sage (« messagerie web »). Pièces jointes volumineuses : MailBridge refuse tout de suite un message trop gros pour le fournisseur.", icone: "receipt_long", kind: "brevo", valeurs: { name: "Sage 50", smtp_login: "sage" } },
  { id: "scanner", titre: "Scanner ou copieur", texte: "Envoi des numérisations par e-mail. L'expéditeur est imposé (ces appareils écrivent souvent une adresse fantaisiste) et un plafond de 200 messages par jour évite les emballements.", icone: "scanner", kind: "smtp", valeurs: { name: "Scanner", smtp_login: "scanner", force_sender: true, daily_limit: 200 } },
  { id: "erp", titre: "ERP ou logiciel métier", texte: "Un logiciel qui envoie ses notifications ou ses documents par un serveur SMTP avec authentification.", icone: "apps", kind: "brevo", valeurs: { name: "Logiciel métier", smtp_login: "logiciel" } },
  { id: "m365", titre: "Boîte Microsoft 365", texte: "Envoi par une boîte Microsoft 365 (la vôtre ou une boîte partagée), avec le message enregistré dans ses Éléments envoyés.", icone: "cloud", kind: "graph", valeurs: { name: "Boîte Microsoft 365", smtp_login: "microsoft" } },
  { id: "vide", titre: "Profil vide", texte: "Partir de zéro et tout choisir soi-même.", icone: "edit_note", kind: "brevo", valeurs: {} },
];

function Modeles({ choisir, annuler }: { choisir: (m: Modele) => void; annuler: () => void }) {
  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center justify-between">
        <h3 className="font-display text-sm font-semibold text-ink">Quel logiciel enverra les e-mails ?</h3>
        <button type="button" className="btn-secondaire btn-petit" onClick={annuler}>
          Annuler
        </button>
      </div>
      <p className="text-xs text-slate">Un modèle pré-remplit le formulaire (nom, identifiant, options conseillées). Vous pourrez tout modifier avant d'enregistrer.</p>
      <ul className="grid grid-cols-1 gap-2 xl:grid-cols-2">
        {MODELES.map((m) => (
          <li key={m.id}>
            <button type="button" className="tuile h-full w-full !items-start text-left" onClick={() => choisir(m)} style={{ "--accent": STYLE_TRANSPORT[m.kind].couleur } as CSSProperties}>
              <span className="puce-icone">
                <Icone nom={m.icone} className="text-[20px]" />
              </span>
              <span className="min-w-0">
                <span className="block text-sm font-medium text-ink">{m.titre}</span>
                <span className="block text-xs text-slate">{m.texte}</span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

function transportParDefaut(kind: TransportConfig["kind"], comptes: AccountView[]): TransportConfig {
  if (kind === "smtp") return { kind, host: "", port: 587, security: "start_tls", username: "", secret_ref: "" };
  if (kind === "graph") {
    const a = comptes.find((c) => c.m365);
    return { kind, account_id: a?.account.id ?? "", mailbox: a?.m365?.address ?? "", mode: "own" };
  }
  return { kind: "brevo", smtp_login: "", smtp_secret_ref: "", api_secret_ref: null };
}

const NOM_TRANSPORT = { brevo: "Brevo", graph: "Microsoft 365", smtp: "SMTP" } as const;
const STYLE_TRANSPORT = {
  brevo: { icone: "campaign", couleur: "#0D9488" },
  graph: { icone: "cloud", couleur: "#2563EB" },
  smtp: { icone: "dns", couleur: "#64748B" },
} as const;

/** Schéma en une ligne de ce qui arrive à un message : logiciel -> MailBridge -> transport -> copie Exchange facultative. */
function Flux({ p }: { p: Profile }) {
  const t = p.transport;
  const style = STYLE_TRANSPORT[t.kind];
  const expediteur = t.kind === "graph" ? t.mailbox : p.sender_email;
  const fleche = <Icone nom="arrow_forward" className="text-[16px] text-slate" />;
  return (
    <div className="flux" aria-label="Chemin d'un message">
      <span className="etape" style={{ "--accent": "#64748B" } as CSSProperties}>
        <Icone nom="computer" className="text-[18px]" />
        Logiciel <span className="font-mono text-xs text-slate">{p.smtp_login}</span>
      </span>
      {fleche}
      <span className="etape" style={{ "--accent": "#0B6E8F" } as CSSProperties}>
        <Icone nom="alternate_email" className="text-[18px]" />
        MailBridge
      </span>
      {fleche}
      <span className="etape" style={{ "--accent": style.couleur } as CSSProperties}>
        <Icone nom={style.icone} className="text-[18px]" />
        {NOM_TRANSPORT[t.kind]} <span className="text-xs text-slate">{expediteur}</span>
      </span>
      {p.copy && (
        <>
          {fleche}
          <span className="etape" style={{ "--accent": "#7C3AED" } as CSSProperties}>
            <Icone nom="inventory_2" className="text-[18px]" />
            Copie dans <span className="text-xs text-slate">{p.copy.mailbox}</span>
          </span>
        </>
      )}
    </div>
  );
}

export function Profils() {
  const [profils, recharger] = usePolling(() => appeler<Profile[]>("list_profiles"), 5_000);
  const [comptes] = usePolling(() => appeler<AccountView[]>("list_accounts"), 20_000);
  const [ecoutes] = usePolling(() => appeler<ListenerStatus[]>("listeners"), 10_000);
  const [edition, setEdition] = useState<Profile | null>(null);
  const [choix, setChoix] = useState(false);

  const liste = profils ?? [];
  // À l'arrivée, ouvrir le premier profil (une seule fois : fermer ou supprimer ensuite ne doit pas imposer de sélection).
  const dejaChoisi = useRef(false);
  useEffect(() => {
    if (!dejaChoisi.current && profils && profils.length > 0) {
      dejaChoisi.current = true;
      setEdition(profils[0]);
    }
  }, [profils]);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <Titre
        module="profils"
        actions={
          <button type="button" className="btn-primaire" onClick={() => {
              setChoix(true);
              setEdition(null);
            }}
          >
            <Icone nom="add" className="text-[18px]" />
            Nouveau profil
          </button>
        }
      >
        Profils d'envoi
      </Titre>
      <p className="pt-3 text-sm text-slate">Un profil relie un identifiant SMTP local (celui que vous saisissez dans votre logiciel : Sage 50, ERP, scanner…) à un moyen d'envoi : Microsoft 365, Brevo ou un serveur SMTP.</p>
      <div className="flex min-h-0 flex-1 gap-5 pt-4">
        <ul className="flex w-[230px] shrink-0 flex-col gap-1 overflow-y-auto">
          {liste.length === 0 && <li className="text-sm text-slate">Aucun profil.</li>}
          {liste.map((p) => (
            <li key={p.id}>
              <button type="button" className={`flex w-full items-start gap-2.5 rounded-md px-2.5 py-2 text-left transition-colors hover:bg-slate-50 ${edition?.id === p.id ? "bg-brand-50" : ""}`} onClick={() => {
                setChoix(false);
                setEdition(p);
              }}>
                <span className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-md" style={{ background: `color-mix(in srgb, ${STYLE_TRANSPORT[p.transport.kind].couleur} 13%, var(--color-white))`, color: STYLE_TRANSPORT[p.transport.kind].couleur }}>
                  <Icone nom={STYLE_TRANSPORT[p.transport.kind].icone} className="text-[18px]" />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium text-ink">{p.name}</span>
                  <span className="block truncate font-mono text-xs text-slate">{p.smtp_login}</span>
                  <span className="mt-1 flex flex-wrap gap-1">
                    <span className="badge">{NOM_TRANSPORT[p.transport.kind]}</span>
                    {p.copy && <span className="badge badge-attente">+ copie Exchange</span>}
                    {!p.enabled && <span className="badge badge-erreur">Désactivé</span>}
                  </span>
                </span>
              </button>
            </li>
          ))}
        </ul>
        <div className="min-w-0 flex-1 overflow-y-auto">
          {choix ? (
            <Modeles
              annuler={() => setChoix(false)}
              choisir={(m) => {
                setChoix(false);
                setEdition({ ...NOUVEAU, ...m.valeurs, transport: transportParDefaut(m.kind, comptes ?? []), copy: m.kind === "graph" ? null : NOUVEAU.copy });
              }}
            />
          ) : edition ? (
            <Editeur
              key={edition.id || "nouveau"}
              depart={edition}
              comptes={comptes ?? []}
              ecoutes={ecoutes ?? []}
              apres={(p) => {
                recharger();
                setEdition(p);
              }}
              fermer={() => {
                recharger();
                setEdition(null);
              }}
            />
          ) : (
            <p className="text-sm text-slate">Sélectionnez un profil ou créez-en un.</p>
          )}
        </div>
      </div>
    </div>
  );
}

function Editeur({ depart, comptes, ecoutes, apres, fermer }: { depart: Profile; comptes: AccountView[]; ecoutes: ListenerStatus[]; apres: (p: Profile) => void; fermer: () => void }) {
  const [p, setP] = useState<Profile>(depart);
  const [sec, setSec] = useState<ProfileSecrets>({});
  const [avis, setAvis] = useState<Avis>(null);
  const [occupe, setOccupe] = useState(false);
  const [test, setTest] = useState<CheckResult[] | null>(null);
  const [testEnCours, setTestEnCours] = useState(false);
  const nouveau = !depart.id;
  const m365 = comptes.filter((c) => c.m365);
  const t = p.transport;

  const maj = (patch: Partial<Profile>) => setP((x) => ({ ...x, ...patch }));
  const majTransport = (patch: Record<string, unknown>) => setP((x) => ({ ...x, transport: { ...x.transport, ...patch } as TransportConfig }));
  const boitesDe = (id: string) => comptes.find((c) => c.account.id === id)?.m365 ?? null;
  const toutesBoites = (id: string) => {
    const d = boitesDe(id);
    return d ? [d.address, ...d.aliases, ...d.mailboxes] : [];
  };

  const enregistrer = async () => {
    setOccupe(true);
    setAvis(null);
    try {
      const saved = await appeler<Profile>("save_profile", { profile: p, secrets: sec });
      setSec({});
      setAvis({ type: "ok", texte: "Profil enregistré." });
      apres(saved);
    } catch (e) {
      setAvis({ type: "erreur", texte: messageErreur(e) });
    } finally {
      setOccupe(false);
    }
  };

  const tester = async () => {
    setTestEnCours(true);
    setTest(null);
    try {
      setTest(await appeler<CheckResult[]>("test_transport", { profile: p, secrets: sec }));
    } catch (e) {
      setTest([{ label: "Test", ok: false, detail: messageErreur(e) }]);
    } finally {
      setTestEnCours(false);
    }
  };

  const champ = "champ-fin w-full";
  return (
    <div className="flex flex-col gap-5">
      {!nouveau && <AideSage profil={p} ecoutes={ecoutes} />}
      <form
        className="flex min-w-0 flex-1 flex-col gap-5"
        onSubmit={(e) => {
          e.preventDefault();
          void enregistrer();
        }}
      >
        <Groupe titre={nouveau ? "Nouveau profil" : p.name} icone="alternate_email">
          {!nouveau && <Flux p={depart} />}
          <div className="grid grid-cols-2 gap-3">
            <Champ label="Nom du profil">
              <input className={champ} value={p.name} onChange={(e) => maj({ name: e.target.value })} required />
            </Champ>
            <Champ label="Identifiant SMTP local" aide="À saisir dans le logiciel d'envoi (champ identifiant / login SMTP). Un identifiant = un profil.">
              <input className={champ} value={p.smtp_login} onChange={(e) => maj({ smtp_login: e.target.value })} required />
            </Champ>
            <Champ label="Adresse expéditrice" aide="Doit être autorisée chez le fournisseur (expéditeur validé Brevo, boîte Exchange…).">
              <input className={champ} type="email" value={p.sender_email} onChange={(e) => maj({ sender_email: e.target.value })} required />
            </Champ>
            <Champ label="Nom affiché (facultatif)">
              <input className={champ} value={p.sender_name ?? ""} onChange={(e) => maj({ sender_name: e.target.value || null })} />
            </Champ>
          </div>
        </Groupe>

        <Groupe titre="Moyen d'envoi" icone="send">
          <div className="groupe-onglets self-start" role="group" aria-label="Moyen d'envoi">
            {(["brevo", "graph", "smtp"] as const).map((k) => (
              <button type="button" key={k} className={`tab-item${t.kind === k ? " actif" : ""}`} aria-pressed={t.kind === k} onClick={() => setP((x) => ({ ...x, transport: transportParDefaut(k, comptes), copy: k === "graph" ? null : x.copy }))}>
                {NOM_TRANSPORT[k]}
              </button>
            ))}
          </div>

          {t.kind !== "smtp" && (
            <p className="flex items-center gap-1.5 text-xs text-slate">
              <Icone nom="straighten" className="text-[16px]" />
              Taille maximale d'un message (pièces jointes comprises) : {t.kind === "brevo" ? "20 Mo" : "35 Mo"}. Au-delà, le logiciel reçoit tout de suite un refus clair, au lieu d'un échec silencieux.
            </p>
          )}

          {t.kind === "brevo" && (
            <div className="grid grid-cols-2 gap-3">
              <Champ label="Identifiant SMTP Brevo" aide="Serveur smtp-relay.brevo.com, port 587.">
                <input className={champ} value={t.smtp_login} onChange={(e) => majTransport({ smtp_login: e.target.value })} required />
              </Champ>
              <Champ label="Clé SMTP Brevo" aide={nouveau ? undefined : "Laisser vide pour conserver la clé enregistrée."}>
                <input className={champ} type="password" autoComplete="off" value={sec.brevo_smtp_key ?? ""} onChange={(e) => setSec({ ...sec, brevo_smtp_key: e.target.value || undefined })} />
              </Champ>
              <Champ label="Clé API Brevo (facultatif)" aide="Sert uniquement à lire le statut de distribution (délivré, ouvert, rebond…).">
                <input className={champ} type="password" autoComplete="off" placeholder={t.api_secret_ref ? "(enregistrée)" : ""} value={sec.brevo_api_key ?? ""} onChange={(e) => setSec({ ...sec, brevo_api_key: e.target.value })} />
              </Champ>
            </div>
          )}

          {t.kind === "smtp" && (
            <div className="grid grid-cols-2 gap-3">
              <Champ label="Serveur">
                <input className={champ} value={t.host} onChange={(e) => majTransport({ host: e.target.value })} required />
              </Champ>
              <div className="grid grid-cols-[96px_1fr] gap-3">
                <Champ label="Port">
                  <input className={champ} type="number" value={t.port} onChange={(e) => majTransport({ port: Number(e.target.value) })} required />
                </Champ>
                <Champ label="Chiffrement">
                  <select className={champ} value={t.security} onChange={(e) => majTransport({ security: e.target.value as SmtpSecurity })}>
                    <option value="start_tls">STARTTLS</option>
                    <option value="implicit">TLS implicite</option>
                    <option value="none">Aucun</option>
                  </select>
                </Champ>
              </div>
              <Champ label="Identifiant">
                <input className={champ} value={t.username} onChange={(e) => majTransport({ username: e.target.value })} />
              </Champ>
              <Champ label="Mot de passe" aide={nouveau ? undefined : "Laisser vide pour conserver le mot de passe enregistré."}>
                <input className={champ} type="password" autoComplete="off" value={sec.smtp_password ?? ""} onChange={(e) => setSec({ ...sec, smtp_password: e.target.value || undefined })} />
              </Champ>
            </div>
          )}

          {t.kind === "graph" &&
            (m365.length === 0 ? (
              <p className="text-sm text-slate">Connectez d'abord un compte Microsoft 365 dans l'onglet Comptes.</p>
            ) : (
              <div className="grid grid-cols-3 gap-3">
                <Champ label="Compte">
                  <select className={champ} value={t.account_id} onChange={(e) => majTransport({ account_id: e.target.value, mailbox: toutesBoites(e.target.value)[0] ?? "" })}>
                    {m365.map((c) => (
                      <option key={c.account.id} value={c.account.id}>
                        {c.m365!.address}
                      </option>
                    ))}
                  </select>
                </Champ>
                <Champ label="Boîte d'envoi">
                  <select className={champ} value={t.mailbox} onChange={(e) => majTransport({ mailbox: e.target.value, mode: e.target.value === boitesDe(t.account_id)?.address ? "own" : t.mode === "own" ? "send_as" : t.mode })}>
                    {toutesBoites(t.account_id).map((b) => (
                      <option key={b}>{b}</option>
                    ))}
                  </select>
                </Champ>
                <Champ label="Mode" aide="« Envoyer en tant que » : le destinataire ne voit que la boîte. « De la part de » : il voit aussi votre nom.">
                  <select className={champ} value={t.mode} onChange={(e) => majTransport({ mode: e.target.value })}>
                    <option value="own">Ma propre boîte</option>
                    <option value="send_as">Envoyer en tant que</option>
                    <option value="on_behalf">Envoyer de la part de</option>
                  </select>
                </Champ>
              </div>
            ))}
        </Groupe>

        <div className="flex flex-col gap-2">
          <button type="button" className="btn-secondaire self-start" disabled={testEnCours} onClick={() => void tester()} title="Se connecte et s'authentifie auprès du fournisseur, sans rien envoyer">
            <Icone nom="wifi_tethering" className="text-[18px]" />
            {testEnCours ? "Test en cours…" : "Tester la connexion"}
          </button>
          {test && (
            <ul className="flex flex-col gap-1 text-[13px]">
              {test.map((r) => (
                <li key={r.label} className="flex items-start gap-2">
                  <span className={`badge mt-0.5 ${r.ok ? "badge-ok" : "badge-erreur"}`}>{r.ok ? "OK" : "Échec"}</span>
                  <span>
                    <b className="font-medium">{r.label}</b> <span className={r.ok ? "text-slate" : "text-red-700"}>{r.detail}</span>
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>

        {t.kind !== "graph" && (
          <Groupe titre="Archivage Exchange" icone="inventory_2">
            <label className="flex items-center gap-2 text-[13px]">
              <input
                type="checkbox"
                checked={!!p.copy}
                disabled={m365.length === 0}
                onChange={(e) => maj({ copy: e.target.checked ? { account_id: m365[0].account.id, mailbox: toutesBoites(m365[0].account.id)[0] ?? "" } : null })}
              />
              Après l'envoi, déposer une copie dans les Éléments envoyés d'une boîte Exchange (sans renvoyer le message)
            </label>
            {m365.length === 0 && <p className="text-xs text-slate">Nécessite un compte Microsoft 365 connecté.</p>}
            {p.copy && (
              <div className="grid grid-cols-2 gap-3">
                <Champ label="Compte">
                  <select className={champ} value={p.copy.account_id} onChange={(e) => maj({ copy: { account_id: e.target.value, mailbox: toutesBoites(e.target.value)[0] ?? "" } })}>
                    {m365.map((c) => (
                      <option key={c.account.id} value={c.account.id}>
                        {c.m365!.address}
                      </option>
                    ))}
                  </select>
                </Champ>
                <Champ label="Boîte à archiver">
                  <select className={champ} value={p.copy.mailbox} onChange={(e) => maj({ copy: { ...p.copy!, mailbox: e.target.value } })}>
                    {toutesBoites(p.copy.account_id).map((b) => (
                      <option key={b}>{b}</option>
                    ))}
                  </select>
                </Champ>
              </div>
            )}
          </Groupe>
        )}

        <Groupe titre="Options d'envoi" icone="tune">
          <div className="grid grid-cols-2 gap-3">
            <Champ label="Copie cachée systématique (Cci)" aide="Une ou plusieurs adresses (séparées par des virgules) qui reçoivent en silence une copie de chaque message, par exemple une boîte d'archive. Personne ne les voit.">
              <input className={champ} value={p.bcc.join(", ")} onChange={(e) => maj({ bcc: [e.target.value] })} placeholder="archive@votre-domaine.fr" />
            </Champ>
            <Champ label="Limite d'envois par 24 h (facultatif)" aide="Au-delà, les messages attendent et partent automatiquement dès qu'une place se libère. Vide = illimité.">
              <input className={champ} type="number" min={1} value={p.daily_limit ?? ""} onChange={(e) => maj({ daily_limit: e.target.value === "" ? null : Number(e.target.value) })} placeholder="illimité" />
            </Champ>
          </div>
        </Groupe>

        <div className="flex flex-col gap-2">
          <label className="flex items-start gap-2 text-[13px]">
            <input type="checkbox" className="mt-0.5" checked={p.force_sender} onChange={(e) => maj({ force_sender: e.target.checked })} />
            <span>
              Forcer l'adresse expéditrice du profil
              <span className="block text-xs text-slate">Remplace l'en-tête From (et l'expéditeur de l'enveloppe) par l'adresse et le nom ci-dessus, quoi qu'envoie le logiciel. L'adresse d'origine passe en Reply-To. Utile quand le logiciel envoie avec une adresse que le fournisseur refuse.</span>
            </span>
          </label>
          <label className="flex items-center gap-2 text-[13px]">
            <input type="checkbox" checked={p.enabled} onChange={(e) => maj({ enabled: e.target.checked })} />
            Profil actif
          </label>
        </div>

        <div className="flex items-center gap-2">
          <button type="submit" className="btn-primaire" disabled={occupe}>
            <Icone nom="save" className="text-[18px]" />
            Enregistrer
          </button>
          <button type="button" className="btn-secondaire" onClick={fermer}>
            Fermer
          </button>
          {!nouveau && (
            <button
              type="button"
              className="btn-secondaire btn-danger ml-auto"
              onClick={() => {
                if (window.confirm(`Supprimer le profil « ${p.name} » ? Sage ne pourra plus envoyer avec cet identifiant.`)) void appeler("delete_profile", { id: p.id }).then(fermer, (e) => setAvis({ type: "erreur", texte: messageErreur(e) }));
              }}
            >
              <Icone nom="delete" className="text-[18px]" />
              Supprimer
            </button>
          )}
        </div>
        <AvisBox avis={avis} />
      </form>
    </div>
  );
}

function AideSage({ profil, ecoutes }: { profil: Profile; ecoutes: ListenerStatus[] }) {
  const [mdp, setMdp] = useState<string | null>(null);
  const [visible, setVisible] = useState(false);
  const [saisie, setSaisie] = useState<string | null>(null);
  const [avisMdp, setAvisMdp] = useState<Avis>(null);
  const [dest, setDest] = useState(() => {
    try {
      return localStorage.getItem("mailbridge.adresse-test") ?? "";
    } catch {
      return "";
    }
  });
  const [avis, setAvis] = useState<Avis>(null);
  const [testId, setTestId] = useState<number | null>(null);
  // Résultat en direct du message de test : envoyé, archivé, distribué, lu (Brevo) sans quitter le profil.
  const [resultat] = usePolling(
    async () => (testId === null ? null : ((await appeler<MessageRecord[]>("list_messages", { profileId: profil.id, text: null, limit: 20 })).find((m) => m.id === testId) ?? null)),
    3_000,
    [testId, profil.id],
  );

  useEffect(() => {
    setTestId(null);
  }, [profil.id]);

  useEffect(() => {
    appeler<string | null>("local_password", { id: profil.id }).then(setMdp, () => setMdp(null));
  }, [profil.id]);

  const ports = ecoutes.filter((e) => e.address).map((e) => e.label.split(" ")[0]);
  const [derniere] = usePolling(() => appeler<number | null>("last_login", { id: profil.id }), 5_000, [profil.id]);
  const ligne = (label: string, valeur: string) => (
    <div className="flex items-center justify-between gap-2 border-b border-slate-100 py-2 last:border-0">
      <div className="min-w-0">
        <p className="text-xs text-slate">{label}</p>
        <p className="truncate font-mono text-[13px]">{valeur}</p>
      </div>
      <BoutonCopier valeur={valeur} />
    </div>
  );

  return (
    <aside className="flex w-full shrink-0 flex-col gap-5 rounded-md bg-slate-50 p-4">
      <Groupe titre="Configurer le logiciel d'envoi" icone="tune">
        <p className="text-xs text-slate">Dans votre logiciel, choisissez l'envoi par serveur SMTP (« messagerie web ») et saisissez ces valeurs. Exemple, Sage 50 : Préférences → Paramètres d'envoi d'e-mail.</p>
        <p className="flex items-center gap-2 text-[13px]">
          <span className={`point ${derniere ? "point-ok" : ""}`} />
          {derniere ? `Un logiciel s'est connecté avec ce profil ${ilYA(derniere)}.` : "Aucun logiciel ne s'est encore connecté avec ce profil."}
        </p>
        <div className="grid grid-cols-1 gap-x-8 xl:grid-cols-2">
          {ligne("E-mail", profil.sender_email)}
          {ligne("Identifiant", profil.smtp_login)}
          <div className="flex items-center justify-between gap-2 border-b border-slate-100 py-2">
            <div className="min-w-0">
              <p className="text-xs text-slate">Mot de passe (local)</p>
              <p className="truncate font-mono text-[13px]">{mdp ? (visible ? mdp : "••••••••••••••••••••") : "—"}</p>
            </div>
            <span className="flex shrink-0 gap-1">
              <button type="button" className="bouton-champ" aria-label={visible ? "Masquer" : "Afficher"} title={visible ? "Masquer" : "Afficher"} onClick={() => setVisible(!visible)}>
                <Icone nom={visible ? "visibility_off" : "visibility"} className="text-[18px]" />
              </button>
              {mdp && <BoutonCopier valeur={mdp} />}
            </span>
          </div>
          {ligne("Serveur sortant (SMTP)", "127.0.0.1")}
          {ecoutes
            .filter((e) => e.address)
            .map((e) => <Fragment key={e.label}>{ligne(`Port · ${e.label.split("· ")[1] === "TLS" ? "TLS direct" : "STARTTLS"}`, e.label.split(" ")[0])}</Fragment>)}
        </div>
        <p className="text-xs text-slate">Ports à l'écoute : {ports.length ? ports.join(", ") : "aucun"}. Choisissez le port selon le chiffrement que votre logiciel propose. Ce mot de passe n'est pas celui de Microsoft 365 : il est généré par MailBridge.</p>
        <div className="flex flex-wrap gap-2">
          <button type="button" className="btn-secondaire btn-petit" onClick={() => setSaisie(saisie === null ? "" : null)} aria-expanded={saisie !== null}>
            <Icone nom="edit" className="text-[16px]" />
            Choisir le mot de passe
          </button>
          <button
            type="button"
            className="btn-secondaire btn-petit"
            onClick={() => {
              if (window.confirm("Générer un nouveau mot de passe local ? Il faudra le ressaisir dans Sage.")) void appeler<string>("regenerate_local_password", { id: profil.id }).then(
                (nouveau) => {
                  setMdp(nouveau);
                  setAvisMdp({ type: "ok", texte: "Nouveau mot de passe généré : à ressaisir dans Sage." });
                },
                (e) => setAvisMdp({ type: "erreur", texte: messageErreur(e) }),
              );
            }}
          >
            <Icone nom="autorenew" className="text-[16px]" />
            Régénérer le mot de passe
          </button>
        </div>
        <AvisBox avis={avisMdp} />
        {saisie !== null && (
          <form
            className="flex flex-col gap-2 rounded-md border border-slate-200 p-3"
            onSubmit={(e) => {
              e.preventDefault();
              void appeler("set_local_password", { id: profil.id, password: saisie }).then(
                () => {
                  setMdp(saisie);
                  setVisible(true);
                  setSaisie(null);
                  setAvisMdp({ type: "ok", texte: "Mot de passe enregistré. Saisissez-le à l'identique dans Sage, et dans MailBridge sur chacun des autres postes." });
                },
                (err) => setAvisMdp({ type: "erreur", texte: messageErreur(err) }),
              );
            }}
          >
            <p className="text-xs text-slate">
              Utile quand la configuration de Sage est partagée entre plusieurs postes : chaque poste fait tourner son propre MailBridge, il faut donc y saisir <b className="font-medium">le même identifiant et le même mot de passe</b> partout. 8 caractères au minimum ; ce n'est pas un mot de passe Microsoft 365 ni Brevo.
            </p>
            <div className="flex gap-2">
              <input className="champ-fin min-w-0 flex-1 font-mono" value={saisie} onChange={(e) => setSaisie(e.target.value)} placeholder="Mot de passe commun à tous les postes" autoComplete="off" spellCheck={false} autoFocus />
              <button type="submit" className="btn-primaire btn-petit" disabled={saisie.length < 8}>
                Enregistrer
              </button>
              <button type="button" className="btn-secondaire btn-petit" onClick={() => setSaisie(null)}>
                Annuler
              </button>
            </div>
          </form>
        )}
      </Groupe>

      <Groupe titre="Tester ce profil" icone="science">
        <p className="text-xs text-slate">Envoie un message de test par le même chemin que votre logiciel (envoi, puis copie Exchange si activée). Le résultat apparaît dans l'historique.</p>
        <div className="flex gap-2">
          <input className="champ-fin min-w-0 flex-1" type="email" placeholder="adresse de test" value={dest} onChange={(e) => setDest(e.target.value)} />
          <button
            type="button"
            className="btn-secondaire"
            disabled={!dest}
            onClick={() => {
              try {
                localStorage.setItem("mailbridge.adresse-test", dest);
              } catch {
                /* stockage indisponible */
              }
              void appeler<number>("test_profile", { id: profil.id, to: dest }).then(
                (id) => {
                  setTestId(id);
                  setAvis(null);
                },
                (e) => setAvis({ type: "erreur", texte: messageErreur(e) }),
              );
            }}
          >
            <Icone nom="send" className="text-[18px]" />
            Tester
          </button>
        </div>
        <AvisBox avis={avis} />
        {resultat && (
          <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 rounded-md border border-slate-200 p-3 text-[13px]" role="status">
            <span className="text-slate">Dernier test :</span>
            <TransportBadge status={resultat.transport_status} />
            {resultat.copy_status !== "not_required" && <CopyBadge status={resultat.transport_status === "failed" ? "not_required" : resultat.copy_status} />}
            {profil.transport.kind === "brevo" && profil.transport.api_secret_ref && <DistributionBadge status={resultat.provider_status} />}
            {resultat.transport_error && <span className="basis-full text-red-700">{resultat.transport_error}</span>}
            {resultat.copy_error && <span className="basis-full text-red-700">{resultat.copy_error}</span>}
          </div>
        )}
      </Groupe>
    </aside>
  );
}
