/** Nom court d'un sujet comme « C=FR, O=Exemple, CN=exemple.fr ». */
export function commonName(subject: string): string {
  const part = (key: string) => new RegExp(`(?:^|, )${key}=([^,]+)`).exec(subject)?.[1];
  return part('CN') ?? part('O') ?? subject;
}

/** Jours entiers avant `notAfter`, en secondes depuis 1970. */
export const daysLeft = (notAfter: number, now: number) =>
  Math.floor((notAfter * 1000 - now) / 86_400_000);
