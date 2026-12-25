import type { LucideIcon } from '@lucide/angular';
import {
  LucideActivity,
  LucideBinary,
  LucideBraces,
  LucideFilePen,
  LucideFingerprint,
  LucideGlobe,
  LucideKeyRound,
  LucideKeySquare,
  LucideLogs,
  LucidePlugZap,
  LucideRadar,
  LucideRectangleEllipsis,
  LucideRoute,
  LucideSearch,
  LucideShieldCheck,
  LucideWaypoints,
} from '@lucide/angular';

export type ToolId =
  | 'tcp'
  | 'ping'
  | 'traceroute'
  | 'dns'
  | 'whois'
  | 'ports'
  | 'tls'
  | 'http'
  | 'cle'
  | 'cles'
  | 'mot-de-passe'
  | 'base64'
  | 'uuid'
  | 'json'
  | 'texte'
  | 'journaux';

export interface Tool {
  readonly id: ToolId;
  readonly label: string;
  readonly text: string;
  readonly icon: LucideIcon;
}

const tool = (id: ToolId, label: string, icon: LucideIcon, text: string): Tool => ({
  id,
  label,
  icon,
  text,
});

export const TOOL_GROUPS: readonly { readonly label: string; readonly tools: readonly Tool[] }[] = [
  {
    label: 'Réseau',
    tools: [
      tool('tcp', 'Test TCP', LucidePlugZap, 'Un service répond-il sur ce port ?'),
      tool('ping', 'Ping', LucideActivity, 'Une machine répond-elle, et en combien de temps ?'),
      tool('traceroute', 'Traceroute', LucideRoute, 'Par où passent les paquets jusqu’à un hôte'),
      tool('dns', 'DNS', LucideWaypoints, 'Les enregistrements d’un nom de domaine'),
      tool('whois', 'Whois', LucideSearch, 'À qui sont un domaine ou une adresse'),
      tool('ports', 'Scan de ports', LucideRadar, 'Les ports ouverts d’une de vos machines'),
      tool(
        'tls',
        'Certificats TLS',
        LucideShieldCheck,
        'Le certificat d’un service, et sa validité',
      ),
      tool('http', 'Client HTTP', LucideGlobe, 'Envoyer une requête et lire la réponse'),
    ],
  },
  {
    label: 'Sécurité',
    tools: [
      tool('cle', 'Générateur de clés SSH', LucideKeySquare, 'Une nouvelle clé dans votre coffre'),
      tool(
        'cles',
        'Gestionnaire de clés SSH',
        LucideKeyRound,
        'Vos clés, dans le coffre et sur ce poste',
      ),
      tool(
        'mot-de-passe',
        'Mots de passe',
        LucideRectangleEllipsis,
        'Tirés au hasard sur cet ordinateur',
      ),
    ],
  },
  {
    label: 'Données',
    tools: [
      tool('base64', 'Base64', LucideBinary, 'Encoder et décoder du texte'),
      tool('uuid', 'UUID', LucideFingerprint, 'Des identifiants uniques'),
      tool('json', 'JSON', LucideBraces, 'Vérifier et mettre en forme'),
      tool('texte', 'Éditeur de texte', LucideFilePen, 'Un fichier de cet ordinateur'),
      tool('journaux', 'Analyse de logs', LucideLogs, 'Trier un journal par gravité et par texte'),
    ],
  },
];

export const TOOLS: readonly Tool[] = TOOL_GROUPS.flatMap(({ tools }) => tools);

export const toolPath = (id: ToolId) => (id === 'cles' ? '/cles-ssh' : `/outils/${id}`);
