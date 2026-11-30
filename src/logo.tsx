/** App logo (same drawing as branding/icone.svg): an envelope on a bridge arch, on a rounded pale-teal square. */
export function Logo({ taille = 20 }: { taille?: number }) {
  return (
    <svg width={taille} height={taille} viewBox="0 0 1024 1024" role="img" aria-label="MailBridge">
      <rect width="1024" height="1024" rx="232" fill="#cfe9f2" />
      <path d="M170 700 C170 420 854 420 854 700" fill="none" stroke="#0b6e8f" strokeWidth="58" strokeLinecap="round" />
      <rect x="170" y="700" width="684" height="58" rx="29" fill="#0b6e8f" />
      <rect x="352" y="400" width="320" height="220" rx="44" fill="#ffffff" />
      <path d="M376 440 L512 540 L648 440" fill="none" stroke="#ff9f80" strokeWidth="34" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}
