/**
 * Arobase logo (rounded square + white "a"), in the colour of this platform in the Arobase icon palette
 * (aro3.stackx.run/icones-arobase/palette.json): Corail #E8543F. Same drawing as branding/icone.svg.
 */
export function Logo({ taille = 20 }: { taille?: number }) {
  return (
    <svg width={taille} height={taille} viewBox="0 0 1133.9 1133.9" role="img" aria-label="MailBridge" className="shrink-0">
      <path d="M865.5,1074.3c-199,13.3-398.1,13.3-597.1,0c-112-7.5-201.3-96.7-208.8-208.8c-13.3-199-13.3-398.1,0-597.1c7.5-112,96.7-201.3,208.8-208.8c199-13.3,398.1-13.3,597.1,0c112,7.5,201.3,96.7,208.8,208.8c13.3,199,13.3,398.1,0,597.1C1066.8,977.5,977.5,1066.8,865.5,1074.3z" fill="#E8543F" />
      <path d="M717,292.3c-47.4-35-107.4-53.9-171.8-48.4C422.1,254.3,323.3,354,314.1,477.2c-11.1,148.6,106.6,273,252.9,273c55.8,0,107.4-18.2,149.4-48.9c11.7-8.5,25.8-13.1,40.2-13.1h0c35.3,0,64-28.7,64-64v-77.7v-99.9v-77.7c0-35.3-28.7-64-64-64h-0.4C742.1,304.9,728.3,300.7,717,292.3z M566.9,650.3c-84.7,0-153.7-68.9-153.7-153.7s68.9-153.7,153.7-153.7c84.7,0,153.7,68.9,153.7,153.7S651.7,650.3,566.9,650.3z" fill="#fff" transform="translate(567 567) scale(1.3) translate(-566.987 -496.579)" />
    </svg>
  );
}
