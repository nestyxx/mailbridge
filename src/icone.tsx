/** Glyphe Material Symbols Outlined (police hébergée avec l'application), le jeu d'icônes de toutes les applications Arobase. */
export function Icone({ nom, className = "" }: { nom: string; className?: string }) {
  return <span className={`material-symbols-outlined ${className}`}>{nom}</span>;
}
