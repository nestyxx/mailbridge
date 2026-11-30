/** Material Symbols Outlined glyph (self-hosted font), the icon set of all Arobase apps. */
export function Icone({ nom, className = "" }: { nom: string; className?: string }) {
  return <span className={`material-symbols-outlined ${className}`}>{nom}</span>;
}
