import ecusson from "../assets/ecusson.ico";

/** Écran d'accueil (aucune source chargée) : grands boutons, glisser-déposer, derniers cas. */
export function Welcome({
  version,
  onImage,
  onFolder,
  onCase,
  onLocal,
  recent,
  onRecent,
  onForget,
}: {
  version: string;
  onImage: () => void;
  onFolder: () => void;
  onCase: () => void;
  onLocal: () => void;
  recent: string[];
  onRecent: (path: string) => void;
  onForget: (path: string) => void;
}) {
  const tiles: [string, string, string, () => void][] = [
    ["💽", "Image", "E01, brute, VHD / VHDX, AD1", onImage],
    ["📁", "Dossier", "Profils extraits (X-Ways, Cellebrite…)", onFolder],
    ["📂", "Ouvrir un cas", "Fichier .nfcase", onCase],
    ["🔎", "Ce poste", "Navigateurs installés ici", onLocal],
  ];
  return (
    <div className="welcome">
      <img src={ecusson} alt="" className="welcomelogo" />
      <h2>NavForensics {version}</h2>
      <p className="muted">Lecture seule des artefacts de navigateurs. Commencez par charger une source :</p>
      <div className="tiles">
        {tiles.map(([icon, title, sub, fn]) => (
          <button key={title} className="tile" onClick={fn}>
            <span className="tileicon" aria-hidden="true">{icon}</span>
            <span className="tiletitle">{title}</span>
            <span className="tilesub">{sub}</span>
          </button>
        ))}
      </div>
      <p className="dropzone">… ou glissez-déposez ici une image, un dossier, des bases ou un cas .nfcase</p>
      {recent.length > 0 && (
        <div className="recent">
          <div className="k">Derniers cas</div>
          {recent.map((p) => (
            <div key={p} className="recentrow">
              <button className="linkbtn" onClick={() => onRecent(p)} title={p}>
                {p.split(/[\\/]/).pop()}
              </button>
              <span className="muted mono recentpath">{p}</span>
              <button className="btn small" onClick={() => onForget(p)} title="Retirer de la liste">✖</button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
