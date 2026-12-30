# Répartition des Items entre les shards : HMAC et slots

> **Statut** : v0.1 (2026-11-16), proposition. Répond à la question **X1** (clé de répartition) de [05_xdb.md](05_xdb.md) et pose les bases de **X6** (évolution de la topologie).
> **Contexte** : la matrice de nodes d'xdb est décrite dans [05_xdb.md](05_xdb.md) ; les identifiants HMAC dans [03_architecture.md](03_architecture.md), §5.3.

---

## 1. En une page

xdb range ses Items dans **S shards**. Pour chaque Item, il faut savoir **dans quel shard il va**, et le retrouver ensuite sans chercher partout.

La méthode tient en trois étapes :

1. L'`item_id` est une **empreinte HMAC** du contenu de l'Item. Elle ressemble à un tirage au hasard.
2. Le début de cette empreinte donne un numéro de **slot**, entre 0 et 1023. Il y a toujours **1024 slots**, quel que soit le nombre de shards.
3. Une **carte des slots** dit à quel shard appartient chaque slot.

```mermaid
flowchart LR
  F["Fichier<br/>facture_edf.pdf"] --> H["HMAC avec la clé du client"]
  H --> ID["item_id<br/>i-91bc4f7a…"]
  ID --> SL["slot = 0x91bc mod 1024<br/>= 444"]
  SL --> MAP["Carte des slots<br/>256–511 → shard 2"]
  MAP --> SH["shard 2"]
  SH --> N["ses D nodes<br/>(2,1) (2,2) (2,3)"]
```

C'est la méthode des ***hash slots*** de Redis Cluster (16 384 slots) ou des ***vBuckets*** de Couchbase (1 024). Le nom générique est ***hash sharding*** avec des **partitions fixes**.

---

## 2. Vocabulaire

| Terme | Définition |
|---|---|
| **HMAC** | Une empreinte d'un contenu, calculée avec une clé secrète. Même contenu et même clé donnent toujours la même empreinte. |
| **Slot** | Un « tiroir » qui regroupe environ 1/1024 des Items. On dit aussi *bucket*. Les slots sont numérotés de 0 à 1023. |
| **N** | Le nombre de slots : **1024**. Il ne change **jamais** (§6). |
| **Carte des slots** | La table qui associe chaque slot à un shard. Elle fait partie de la topologie d'xdb. |
| **Shard**, **dup**, **node** | Voir [05_xdb.md](05_xdb.md), §2. |

---

## 3. L'empreinte HMAC

### 3.1 Ce que c'est

On donne deux choses à une fonction HMAC :

- un contenu, par exemple les octets de `facture_edf.pdf` ;
- une clé secrète, ici `k_id`, la clé d'identifiants du client ([03_architecture.md](03_architecture.md), §11.1).

Elle rend un code de 32 octets, qui s'écrit par exemple `91bc4f7a…`. L'`item_id` est ce code précédé de `i-` : `i-91bc4f7a…`.

### 3.2 Ses propriétés

| Propriété | Exemple | Ce qu'on en tire |
|---|---|---|
| **Même contenu, même code.** | La facture EDF reçue dans deux emails donne deux fois `i-91bc4f7a…`. | Le dédoublonnage (décision n°4) et la répartition : le même Item va toujours dans le même shard. |
| **Un octet change, tout le code change.** | `facture_edf_v2.pdf` donne `i-03f7e2d1…`, sans rapport avec le premier code. | Les codes sont **répartis uniformément** : chaque slot reçoit à peu près autant d'Items. |
| **Sans la clé, on ne peut pas calculer le code.** | Un tiers qui possède la même facture ne peut pas vérifier que doka la connaît. | Personne ne peut fabriquer des fichiers qui tombent tous dans le même shard pour le surcharger. |
| **La clé change d'un client à l'autre.** | Le même PDF chez ACME et chez Durand donne deux codes différents. | Les deux copies sont deux Items distincts, éventuellement dans deux shards différents. C'est normal : les clients ne partagent rien. |

L'empreinte n'a donc **pas besoin d'être hachée une seconde fois** : elle est déjà aussi « aléatoire » que n'importe quelle fonction de hachage.

---

## 4. Du code au slot

### 4.1 La règle

> **slot = (les 2 premiers octets de l'empreinte, lus comme un nombre) mod 1024**

Les 2 premiers octets valent de 0 à 65 535. 65 536 est un multiple exact de 1024 : chaque slot reçoit donc la même part des codes possibles.

Le calcul porte sur les **octets** de l'empreinte, pas sur sa forme écrite. Avec un `item_id` écrit en hexadécimal, ces 2 octets sont les **4 premiers caractères** après `i-`.

### 4.2 Exemples

| Item | `item_id` | 4 premiers caractères | En décimal | Slot |
|---|---|---|---|---|
| Facture EDF | `i-91bc…` | `91bc` | 37 308 | 37 308 mod 1024 = **444** |
| Contrat | `i-03f7…` | `03f7` | 1 015 | **1015** |
| Photo | `i-e512…` | `e512` | 58 642 | **274** |
| Devis | `i-5a07…` | `5a07` | 23 047 | **519** |
| Email | `i-2c40…` | `2c40` | 11 328 | **64** |

En Rust :

```rust
fn slot_of(hmac: &[u8; 32]) -> u16 {
    u16::from_be_bytes([hmac[0], hmac[1]]) % 1024
}
```

---

## 5. Du slot au shard

### 5.1 La carte des slots

Au départ, avec **S = 4**, les 1024 slots sont coupés en 4 blocs de 256 :

| Slots | Shard |
|---|---|
| 0 – 255 | 1 |
| 256 – 511 | 2 |
| 512 – 767 | 3 |
| 768 – 1023 | 4 |

Nos exemples se rangent ainsi :

| Item | Slot | Shard |
|---|---|---|
| Email | 64 | **1** |
| Photo | 274 | **2** |
| Facture EDF | 444 | **2** |
| Devis | 519 | **3** |
| Contrat | 1015 | **4** |

Deux des cinq exemples tombent dans le shard 2 : c'est le hasard des petits nombres. Sur des milliers d'Items, chaque shard en porte environ un quart.

### 5.2 Dans la topologie

La carte s'ajoute à la configuration de la topologie ([05_xdb.md](05_xdb.md), §3.2) :

```yaml
xdb:
  shards: 4        # S
  dups: 3          # D
  slots: 1024      # N, fixé une fois pour toutes
  slot_map:
    - { shard: 1, slots: "0-255" }
    - { shard: 2, slots: "256-511" }
    - { shard: 3, slots: "512-767" }
    - { shard: 4, slots: "768-1023" }
  nodes:
    - …
```

xdb vérifie au chargement que **chaque slot appartient à un shard et à un seul**.

### 5.3 Qui fait le calcul du slot et du shard ?

**C'est xdb**, pas les services de niveau 1. Ils n'envoient que l'`item_id` ; xdb en déduit le slot, puis le shard. Le niveau 1 ignore tout de la matrice ([03_architecture.md](03_architecture.md), §8).

L'`item_id` lui-même est calculé **avant**, par le service **Split** (niveau 1), avec la clé `k_id` du client. xdb ne pourrait pas le faire : il ne connaît jamais les clés. Il n'en a pas besoin pour le slot, qui se lit directement dans l'`item_id`.

### 5.4 Ce que ça donne pour chaque opération

| Opération | Ce que fait xdb |
|---|---|
| **Écrire** un Item | Calcule son slot, lit la carte, écrit sur les **D nodes** de ce shard. |
| **Lire** un Item par son id | Même calcul, puis lit sur **1 dup** de ce shard. |
| **Lier** une PJ déjà connue (Split) | Même calcul : on sait dans quel shard chercher. La création conditionnelle se fait sur **un seul shard**, ce qui règle la course L5 de [04_revue.md](04_revue.md). |
| **Rechercher** | Interroge **tous les shards** ([05_xdb.md](05_xdb.md), §7). La carte ne sert pas. |

### 5.5 Ce qui suit l'Item

Tout ce qui concerne un Item va dans **son** shard (co-localisation, [05_xdb.md](05_xdb.md), §4.2) : ses tags, son `item_doc`, ses chunks, ses lexèmes et ses vecteurs. Leur clé commence par l'`item_id`, ils ont donc le même slot.

Chaque table d'un node porte une colonne **`slot`**, indexée. Elle se recalcule à partir de l'`item_id`, mais elle permet de lire tout un slot en une requête (`WHERE slot = 444`), ce qui sert au déménagement (§6).

### 5.6 La séparation des clients

> **Remarque** : dans un node, **chaque client a ses propres schémas**, comme en v1 (`cs_<customer>`, `fs_<customer>`). La séparation entre clients est donc faite **par nature** : les Items de deux clients ne sont jamais dans les mêmes tables.

xdb sait quels schémas utiliser grâce au code client. Ce code est contenu dans l'identifiant de session, et il est transmis automatiquement d'un service à l'autre ([03_architecture.md](03_architecture.md), §8.2) : un appel ne peut pas viser le mauvais client par erreur.

Les slots et les shards ne servent donc **pas** à isoler les clients. Ils servent seulement à **répartir la charge** entre les machines. Un même slot, par exemple le 444, existe dans les schémas de chaque client, sur le même shard :

| Shard 2, slot 444 | Schémas |
|---|---|
| Items du client ACME dont le slot vaut 444 | schémas d'ACME |
| Items du client Durand dont le slot vaut 444 | schémas de Durand |

---

## 6. Ajouter des shards

### 6.1 Le problème du calcul naïf

Sans slots, on ferait `shard = code mod S`. En passant de S = 4 à S = 6, un Item reste à sa place seulement si `code mod 4` et `code mod 6` donnent le même résultat : c'est le cas d'**un Item sur trois**. Les **deux tiers** des Items devraient déménager.

### 6.2 Avec les slots

On ne recalcule rien : les Items gardent leur slot. On **déplace des slots entiers** vers les nouveaux shards, en en prenant un peu à chaque ancien shard.

Passage de S = 4 à S = 6 : chaque ancien shard garde 171 slots et en cède 85. Les deux nouveaux shards reçoivent 170 slots chacun.

| Shard | Avant | Après |
|---|---|---|
| 1 | 0 – 255 | 0 – 170 |
| 2 | 256 – 511 | 256 – 426 |
| 3 | 512 – 767 | 512 – 682 |
| 4 | 768 – 1023 | 768 – 938 |
| 5 | — | 171 – 255 et 427 – 511 |
| 6 | — | 683 – 767 et 939 – 1023 |

340 slots sur 1024 déménagent, soit **un tiers** des Items. C'est le minimum possible : les nouveaux shards doivent bien recevoir leur part. Pour nos exemples :

| Item | Slot | Avant | Après |
|---|---|---|---|
| Email | 64 | 1 | 1 |
| Photo | 274 | 2 | 2 |
| Facture EDF | 444 | 2 | **5** (déménage) |
| Devis | 519 | 3 | 3 |
| Contrat | 1015 | 4 | **6** (déménage) |

### 6.3 Le déménagement d'un slot, en principe

Pour chaque slot à déplacer :

1. **Copier** les lignes du slot (`WHERE slot = x`) vers les D nodes du nouveau shard.
2. **Rattraper** les écritures faites sur ce slot pendant la copie.
3. **Basculer** la carte : le slot appartient désormais au nouveau shard. Les nouvelles écritures y vont.
4. **Effacer** le slot dans l'ancien shard.

Entre les étapes 1 et 4, un slot existe dans deux shards. Pour qu'une recherche ne renvoie pas deux fois le même Item, **chaque engine ne renvoie que les Items dont le slot appartient à son shard** d'après la carte en vigueur.

Le détail (gestion des écritures pendant la copie, version de la carte partagée par tous les orchestrateurs) reste à écrire (X6).

### 6.4 La règle qui ne bouge pas

> **N = 1024 ne change jamais.**

Changer N changerait le slot de presque tous les Items : on retomberait sur le déménagement du §6.1. 1024 slots suffisent jusqu'à plusieurs dizaines de shards : avec 32 shards, chacun porte encore 32 slots, et l'équilibre se règle à 3 % près.

---

## 7. Pourquoi pas un shard par client ?

C'était l'autre piste de X1. Elle a un avantage : une recherche ne toucherait qu'un shard. Mais :

- **un gros client remplit son shard** pendant que les autres restent vides, et on ne peut pas le couper en deux ;
- **un petit client n'utilise qu'un shard**, donc une seule machine pour ses recherches.

Avec les slots, chaque shard porte une part de **chaque** client (dans ses schémas à lui, §5.6), et chaque shard ressemble aux autres. Cela a un second avantage : pour estimer combien d'Items une condition va garder, **un seul shard suffit**, puisqu'il est représentatif des autres ([05_xdb.md](05_xdb.md), §10.1).

Le prix à payer : une recherche, même pour un petit client, interroge les S shards. Avec S = 4, c'est acceptable.

---

## 8. À définir

| # | Sujet | Question | Piste |
|---|---|---|---|
| R1 | **Units** | Où ranger les Units dans xdb ? | La même règle, appliquée à l'`unit_id` (`u-` + HMAC). Les Items d'un Unit peuvent alors être dans d'autres shards que lui. |
| R2 | **Format de l'`item_id`** | Hexadécimal, base32 ? | Indifférent pour le slot, qui se calcule sur les octets (§4.1). À fixer pour l'API. |
| R3 | **Déménagement** | Le protocole exact du §6.3. | Rejoint X6 de [05_xdb.md](05_xdb.md). |
| R4 | **Version de la carte** | Comment tous les orchestrateurs voient-ils la même carte au même moment ? | Un numéro de version dans la topologie, vérifié à chaque requête. |
