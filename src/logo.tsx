/** App icon (same drawing as branding/icone.svg): a white envelope on a bridge arch, on a rounded teal square. */
export function Logo({ taille = 20 }: { taille?: number }) {
  return (
    <svg width={taille} height={taille} viewBox="0 0 1024 1024" role="img" aria-label="MailBridge" className="shrink-0">
      <rect width="1024" height="1024" rx="232" fill="#0b6e8f" />
      <path d="M170 700 C170 420 854 420 854 700" fill="none" stroke="#c9eef8" strokeWidth="58" strokeLinecap="round" />
      <rect x="170" y="700" width="684" height="58" rx="29" fill="#c9eef8" />
      <rect x="352" y="400" width="320" height="220" rx="44" fill="#ffffff" />
      <path d="M376 440 L512 540 L648 440" fill="none" stroke="#0b6e8f" strokeWidth="34" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}
