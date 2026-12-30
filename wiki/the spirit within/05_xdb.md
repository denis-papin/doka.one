# xdb — Le moteur de stockage et de recherche

> **Statut** : v0.3 (2026-11-15). Ce document décrit la **topologie** d'xdb (hosts, shards, dups, nodes, les trois schémas d'un node), la **combinaison des sous-requêtes** d'une recherche (§6) et son **exécution** par les orchestrateurs et les engines (§7).
> **Contexte** : [03_architecture.md](03_architecture.md), décision n°22 et §8. Les services de niveau 1 ne parlent à xdb que par son API ; ce document décrit ce qu'il y a derrière.
> **Pas encore traité** : la compilation du DFS, la répartition des données entre shards, la réplication entre dups et les signatures de l'API (§9).

---

## 1. En une page

xdb est une **matrice de nodes PostgreSQL**. La matrice a deux dimensions :

- **S shards** : les données sont **partagées** entre les shards. Chaque shard porte une partie des Items.
- **D dups** : chaque shard est **dupliqué** D fois. Les D copies d'un même shard contiennent les mêmes données.

L'intersection d'un shard `s` et d'une copie `d` est un **node**, noté **node (s,d)**. La matrice compte donc S × D nodes.

Chaque node sait traiter **trois types de filtres**, chacun dans son propre schéma PostgreSQL :

| Schéma | Filtre | Contenu |
|---|---|---|
| `tags` | Filtre DFS sur les tags | Les Items et leurs tags typés |
| `fulltext` | Recherche plein texte | Les lexèmes hachés de chaque chunk |
| `vectors` | Recherche sémantique | Le vecteur tourné de chaque chunk |

Chaque node fait tourner deux services : un **orchestrateur** et un **engine**. Une recherche reçue par un orchestrateur est **distribuée** (*spread*) sur un node de chaque shard ; chaque engine filtre, trie et complète ses résultats ; l'orchestrateur les **rassemble** (*gather*).

---

## 2. Vocabulaire

| Terme | Définition |
|---|---|
| **Host** | Un serveur physique ou virtuel. Il héberge un ou plusieurs nodes. |
| **Shard** | Une partition des données. Un Item appartient à **un seul** shard. Les shards sont numérotés de 1 à S. |
| **Dup** | Une copie d'un shard. Toutes les dups d'un shard ont le même contenu. Elles sont numérotées de 1 à D. |
| **Node (s,d)** | La dup `d` du shard `s`. C'est l'unité d'exécution d'xdb : une base PostgreSQL avec ses trois schémas. |
| **Matrice** | L'ensemble des S × D nodes, décrit par la **topologie**. |
| **S** | Le nombre de shards. Il fixe la **capacité de stockage** : chaque node porte environ 1/S des données. |
| **D** | Le nombre de dups. Il fixe la **tolérance aux pannes** et la **capacité de lecture** : D copies de chaque shard peuvent répondre. |
| **Spread** | La distribution d'une requête sur un node de chaque shard. |
| **Gather** | Le rassemblement et la fusion des réponses des shards. |
| **TR, FTR, VR** | Les trois sous-requêtes d'une recherche : tags, plein texte, vectorielle (§6.1). |
| **Orchestrateur** | Le service d'un node qui reçoit une recherche, la distribue et rassemble les réponses (§7). |
| **Engine** | Le service d'un node qui exécute les sous-requêtes sur sa base et renvoie des résultats complets (§7). |
| **Hydratation** | L'ajout des attributs, métadonnées et tags à chaque Item trouvé (§7.4). |
| **LSQ** | La requête leader (*lead sub query*) : la sous-requête qui fixe l'ordre des résultats ; les autres la filtrent (§6.2). |

---

## 3. Topologie de référence : S = 4, D = 3

Trois serveurs, `host-a`, `host-b` et `host-c` :

| Host | Nodes |
|---|---|
| `host-a` | node (1,1) · node (2,1) · node (3,1) · node (4,1) |
| `host-b` | node (1,2) · node (2,2) · node (3,2) · node (4,2) |
| `host-c` | node (1,3) · node (2,3) · node (3,3) · node (4,3) |

Vue en matrice (shards en lignes, dups en colonnes) :

|  | dup-1 | dup-2 | dup-3 |
|---|---|---|---|
| **shard-1** | (1,1) · `host-a` | (1,2) · `host-b` | (1,3) · `host-c` |
| **shard-2** | (2,1) · `host-a` | (2,2) · `host-b` | (2,3) · `host-c` |
| **shard-3** | (3,1) · `host-a` | (3,2) · `host-b` | (3,3) · `host-c` |
| **shard-4** | (4,1) · `host-a` | (4,2) · `host-b` | (4,3) · `host-c` |

```mermaid
flowchart TB
  subgraph HA["host-a"]
    N11["node (1,1)"]
    N21["node (2,1)"]
    N31["node (3,1)"]
    N41["node (4,1)"]
  end
  subgraph HB["host-b"]
    N12["node (1,2)"]
    N22["node (2,2)"]
    N32["node (3,2)"]
    N42["node (4,2)"]
  end
  subgraph HC["host-c"]
    N13["node (1,3)"]
    N23["node (2,3)"]
    N33["node (3,3)"]
    N43["node (4,3)"]
  end
  N11 -. "shard-1" .- N12 -.- N13
  N21 -. "shard-2" .- N22 -.- N23
  N31 -. "shard-3" .- N32 -.- N33
  N41 -. "shard-4" .- N42 -.- N43
```

Ce que donne cette topologie :

- **12 nodes** (S × D = 4 × 3), 4 par host.
- **Chaque host porte une copie complète des données** : une dup de chaque shard. C'est vrai ici parce que chaque host a la même dup `d` de tous les shards.
- **Perte d'un host** : chaque shard garde 2 dups sur 3. xdb continue à lire et à écrire.
- **Perte de deux hosts** : chaque shard garde 1 dup. xdb répond toujours, mais sans aucune marge.
- **Une recherche mobilise 4 nodes** (un par shard), répartis sur les 3 hosts (§7.2). Chaque shard ayant 3 dups, la charge peut tourner d'un host à l'autre.

### 3.1 Règle de placement

> **Les dups d'un même shard sont toujours sur des hosts différents.**

Sinon, la perte d'un seul host ferait perdre plusieurs copies du même shard, et D ne mesurerait plus la tolérance aux pannes. La topologie de référence respecte cette règle : `host-x` porte uniquement la dup `x` des shards.

Le nombre de hosts n'est pas forcément égal à D. Il faut au moins D hosts pour respecter la règle ; au-delà, un host peut porter des dups différentes de shards différents (par exemple (1,1) et (2,2)).

### 3.2 Description de la topologie

La topologie est une donnée de configuration, lue par xdb au démarrage. Esquisse :

```yaml
xdb:
  shards: 4        # S
  dups: 3          # D
  nodes:
    - { node: [1, 1], host: host-a, dsn: "postgres://host-a:5432/xdb_s1_d1" }
    - { node: [2, 1], host: host-a, dsn: "postgres://host-a:5432/xdb_s2_d1" }
    - { node: [3, 1], host: host-a, dsn: "postgres://host-a:5432/xdb_s3_d1" }
    - { node: [4, 1], host: host-a, dsn: "postgres://host-a:5432/xdb_s4_d1" }
    - { node: [1, 2], host: host-b, dsn: "postgres://host-b:5432/xdb_s1_d2" }
    - { node: [2, 2], host: host-b, dsn: "postgres://host-b:5432/xdb_s2_d2" }
    - { node: [3, 2], host: host-b, dsn: "postgres://host-b:5432/xdb_s3_d2" }
    - { node: [4, 2], host: host-b, dsn: "postgres://host-b:5432/xdb_s4_d2" }
    - { node: [1, 3], host: host-c, dsn: "postgres://host-c:5432/xdb_s1_d3" }
    - { node: [2, 3], host: host-c, dsn: "postgres://host-c:5432/xdb_s2_d3" }
    - { node: [3, 3], host: host-c, dsn: "postgres://host-c:5432/xdb_s3_d3" }
    - { node: [4, 3], host: host-c, dsn: "postgres://host-c:5432/xdb_s4_d3" }
```

xdb vérifie au chargement que chaque couple `(s,d)` apparaît une fois et une seule, et que la règle de placement (§3.1) est respectée.

Le profil « équipe » de [03_architecture.md](03_architecture.md) (§14.2) est la matrice **S = 1, D = 1** : un seul node, sur un seul host.

---

## 4. Le node

Un node est une **base PostgreSQL**. Proposition : les nodes d'un même host partagent l'instance PostgreSQL du host, avec une base par node (`xdb_s<s>_d<d>`). Ce choix est discuté au §9.

Un node ne connaît que **son shard** : sa base ignore l'existence des autres nodes. C'est l'orchestrateur (§7) qui distribue les requêtes et rassemble les réponses.

### 4.1 Les trois schémas

Les trois schémas sont **séparés** : chacun a ses tables, ses index et répond à un seul type de filtre. Ils partagent la même clé, l'`item_id`, ce qui permet d'intersecter leurs résultats.

> **Note** : chaque client a ses propres schémas, comme en v1. Les trois schémas décrits ici existent donc pour chaque client ; la séparation entre clients est implicite dans la suite du document.

**`tags`** — filtre sur les tags (DFS)

- Les Items du shard : identité, structure, cycle de vie, et leurs tags typés (`string`, `int`, `double`, `date`, `datetime`, `bool`, `link`, `multi`), décrits au §8.3 de [03_architecture.md](03_architecture.md).
- Répond à une condition DFS typée par l'**ensemble des `item_id`** qui la satisfont, éventuellement **triés** par un tag ou un champ (`created`, `name`…).
- C'est le schéma le plus proche de la v1 : la table `tag_value` et la compilation DFS → SQL actuelles s'y transposent.

**`fulltext`** — recherche plein texte

- Pour chaque chunk : `item_id`, rang du chunk, lexèmes hachés (HMAC, §6.2 de [03_architecture.md](03_architecture.md)).
- Répond à une liste de lexèmes par les **`item_id` qui les contiennent**, avec un **score** et le **chunk** qui a le mieux matché.
- Les lexèmes sont opaques : aucune configuration linguistique de PostgreSQL ne s'applique (configuration `simple`).

**`vectors`** — recherche sémantique

- Pour chaque chunk : `item_id`, rang du chunk, vecteur tourné (pgvector).
- Répond à un vecteur de requête par les **`item_id` les plus proches**, avec une **distance** et le **chunk** le plus proche.

Les chunks chiffrés (texte à afficher) ne servent à aucun filtre. Leur place, dans `tags` ou dans un quatrième schéma de stockage, reste à décider (§9).

### 4.2 Co-localisation

> **Tout ce qui concerne un Item est dans le même shard** : ses tags, ses lexèmes et ses vecteurs.

C'est ce qui permet à un node de combiner les trois filtres **localement**, sans échanger d'`item_id` avec les autres shards. L'intersection « tags ET plein texte ET vecteurs » se fait donc dans chaque node, et le gather n'a plus qu'à fusionner des listes déjà filtrées. Cette mécanique est décrite au §6.

---

## 5. Lectures et écritures, en principe

| | Nodes concernés | Principe |
|---|---|---|
| **Écriture** d'un Item | Les **D** nodes de **son** shard | Chaque dup doit recevoir l'écriture pour rester identique aux autres. |
| **Lecture** d'un Item par son id | **1** node de son shard | N'importe quelle dup disponible. |
| **Recherche** | **1** node de **chaque** shard, soit S nodes | Spread sur une dup par shard, puis gather. |

Le choix de la dup interrogée (au hasard, la moins chargée, la plus proche) et la manière de garder les dups identiques sont à définir (§9). Pour la recherche, voir §7.2.

---

## 6. Recherche : sous-requêtes et intersection

### 6.1 Décomposition d'une requête DFS 2.0

Une requête DFS 2.0 (référence : [doka-filter-syntax-DFS 2.0 (draft).md](<../../_ai/specs/doka-filter-syntax-DFS 2.0 (draft).md>) ; discussion : [dfs-2.0-doka-recherche-vectorielle.md](dfs-2.0-doka-recherche-vectorielle.md), §8 et §9) a deux parties : un **filtre** et une clause **`SORT BY`**. La compilation la découpe en **trois sous-requêtes**, une par schéma du node :

| Sous-requête | Abréviation | Schéma | Origine dans le DFS | Produit |
|---|---|---|---|---|
| Requête sur les tags | **TR** | `tags` | Les conditions sur les tags, compilées en SQL **comme dans la v1** | Des `item_id`, triables par tag ou par champ |
| Requête plein texte | **FTR** | `fulltext` | Les conditions `text ~ "…"`, normalisées en lexèmes hachés | Des `item_id` qui contiennent les lexèmes |
| Requête vectorielle | **VR** | `vectors` | `SORT BY meaning("…")`, transformé en vecteur tourné | Des `item_id` classés par distance |

Chaque sous-requête est **facultative**. VR n'existe que s'il y a un `SORT BY meaning(…)`.

**Les trois sous-requêtes ne se combinent que par `AND`.** Le résultat est toujours `TR ∩ FTR ∩ VR`, restreint aux sous-requêtes présentes. Il n'y a jamais de `OR` entre deux sous-requêtes. Conséquence pour la grammaire : une condition `text ~ "…"` ne peut apparaître qu'au premier niveau du filtre, reliée au reste par `AND`. Le compilateur refuse un DFS où elle se trouve sous un `OR` (par exemple `color == RED OR text ~ "bail"`).

### 6.2 La requête leader (LSQ)

> **Convention d'écriture** : dans `A ∩ B`, le jeu de données **A** est lu dans son ordre et **filtré** d'après les `item_id` de **B**. L'opération n'est donc pas commutative : `A ∩ B` garde l'ordre de A, `B ∩ A` celui de B. Les parenthèses indiquent ce qui est calculé en premier : dans `VR ∩ (FTR ∩ TR)`, on calcule d'abord FTR filtrée par TR, puis on filtre VR par ce résultat.

Parmi les sous-requêtes présentes, une seule fixe **l'ordre** des résultats : c'est la **requête leader** (*lead sub query*, **LSQ**). Les autres sont des **filtres** : elles ne font que retirer des `item_id` à la LSQ.

Le principe d'exécution, dans chaque node :

1. lire la LSQ **par blocs** d'`item_id`, dans son ordre ;
2. ne garder dans chaque bloc que les `item_id` qui satisfont aussi les autres sous-requêtes ;
3. s'arrêter dès qu'on a assez de résultats pour la page demandée.

Grâce à la co-localisation (§4.2), les trois schémas d'un Item sont dans le même node : toute l'intersection se fait **localement**, sans échange entre shards. Le gather (§6.6) ne fait que fusionner les listes déjà filtrées de chaque shard.

Le choix de la LSQ dépend du `SORT BY`. Il y a deux cas.

### 6.3 Cas 1 : `SORT BY` sur un tag (ou sans `SORT BY`)

Il n'y a pas de `SORT BY meaning(…)`, donc **pas de VR**. La LSQ est forcément **TR**, puisque c'est elle qui porte l'ordre (tri par tag, ou tri par défaut sur la date).

```
résultat = TR ∩ FTR        LSQ = TR, FTR filtre par item_id
```

- TR est lue par blocs, dans l'ordre du tri.
- FTR filtre chaque bloc : `item_id ∈ bloc` **et** contient les lexèmes.
- Sans FTR, c'est exactement la requête de la v1.

**Cas non filtrant.** Il se peut que `TR ∩ FTR` ne donne rien, bloc après bloc : la LSQ est large, FTR est très sélective, et les rares Items qui passent FTR sont loin dans l'ordre de TR. Le node lit alors toute TR pour ne presque rien garder. Ce cas peut être **détecté à la compilation** (§6.5), grâce au degré de filtrage estimé de chaque sous-requête.

**Si la requête reste non déterministe** — c'est-à-dire que la compilation ne peut pas garantir qu'une page sera remplie en un nombre borné de blocs — le traitement est **mis en attente** et l'utilisateur choisit :

| Choix | Effet |
|---|---|
| **Annuler** | La requête est abandonnée. |
| **Poursuivre ainsi** | La requête s'exécute telle quelle, quel qu'en soit le coût. |
| **Poursuivre sans FTR** | La condition plein texte est retirée ; il ne reste que TR. |

### 6.4 Cas 2 : `SORT BY meaning(…)`

La LSQ est **VR** : le degré de correspondance vectorielle fixe l'ordre des `item_id`. Les autres sous-requêtes **restreignent l'ensemble de données** sur lequel VR travaille.

La compilation choisit l'ordre des intersections selon le **degré de filtrage** de TR et de FTR. Quatre plans sont possibles ; la partie entre parenthèses est calculée en premier et sert d'ensemble de candidats :

| Plan | Lecture | Quand |
|---|---|---|
| `(VR ∩ FTR) ∩ TR` | VR parcourt ses voisins par blocs ; chaque bloc est filtré par FTR, puis par TR. | TR et FTR peu filtrants ; FTR plus filtrant que TR. |
| `(VR ∩ TR) ∩ FTR` | VR parcourt ses voisins par blocs ; chaque bloc est filtré par TR, puis par FTR. | TR et FTR peu filtrants ; TR plus filtrant que FTR. |
| `VR ∩ (FTR ∩ TR)` | On calcule d'abord les candidats `FTR ∩ TR`, menés par FTR ; VR ne classe que ces candidats. | Les candidats sont peu nombreux ; FTR est la plus filtrante. |
| `VR ∩ (TR ∩ FTR)` | On calcule d'abord les candidats `TR ∩ FTR`, menés par TR ; VR ne classe que ces candidats. | Les candidats sont peu nombreux ; TR est la plus filtrante. |

Les deux premiers plans parcourent l'index vectoriel et filtrent au fil de l'eau : ils conviennent quand presque tout passe les filtres. Les deux derniers calculent une distance exacte sur un petit ensemble : ils conviennent quand les filtres sont très sélectifs. Si TR ou FTR est absente, les plans se réduisent à `VR ∩ X` ou `VR ∩ (X)`.

**Si la requête reste non déterministe**, le traitement est **mis en attente** et l'utilisateur choisit :

| Choix | Effet |
|---|---|
| **Annuler** | La requête est abandonnée. |
| **Poursuivre ainsi** | Le plan choisi s'exécute tel quel, quel qu'en soit le coût. |
| **Poursuivre sans TR** | Le filtre sur les tags est retiré. |
| **Poursuivre sans FTR** | La condition plein texte est retirée. |

### 6.5 Compilation (à décrire)

La compilation du DFS sera décrite dans un document à part. Pour la recherche, elle doit produire :

- les sous-requêtes TR, FTR et VR présentes ;
- la LSQ (cas 1 ou cas 2) ;
- le **degré de filtrage** estimé de TR et de FTR ;
- le **plan** d'intersection (cas 2) ;
- un **verdict** : déterministe, ou non déterministe avec la liste des choix à proposer à l'utilisateur.

### 6.6 Gather

Chaque shard renvoie une liste **déjà intersectée et déjà triée** selon la LSQ. L'orchestrateur (§7) fusionne les S listes :

- **Cas 1** : fusion des listes triées par la clé de tri (fusion de S flux triés).
- **Cas 2** : fusion par distance. Les distances sont comparables d'un shard à l'autre, puisque tous les vecteurs d'un client subissent la même rotation. Pour une page de k résultats, chaque shard renvoie ses k meilleurs, et le gather garde les k meilleurs des S × k.

La mise en attente (cas 1 et 2) est décidée **avant** le spread, à partir du verdict de la compilation : on ne la déclenche pas node par node.

---

## 7. Exécution : orchestrateur et engines

### 7.1 Deux services par node

Chaque node a **deux microservices**, qui tournent sur le même host que son instance PostgreSQL :

| Service | Rôle |
|---|---|
| **Orchestrateur** | Reçoit une requête de recherche : le DFS déjà parsé et typé par le Query de niveau 1 (§8.4 de [03_architecture.md](03_architecture.md)). Il la compile (§6.5), choisit les nodes à interroger (*spread*, §7.2), envoie les sous-requêtes aux engines, rassemble leurs réponses (*gather*, §7.3) et renvoie le résultat final. N'importe quel orchestrateur peut recevoir une requête. |
| **Engine** | Exécute sur la base de **son** node les sous-requêtes TR, FTR et VR et leur intersection (§6.2 à §6.4). Il renvoie une liste **pleinement filtrée et triée**, avec les attributs de chaque Item (§7.4). Il ne parle qu'à sa base PostgreSQL locale. |

Avec la topologie de référence, chaque host fait donc tourner une instance PostgreSQL (4 bases), 4 orchestrateurs et 4 engines.

### 7.2 Spread

> **Tous les shards sont interrogés**, une dup par shard. Les dups choisies sont **réparties sur les hosts existants**.

Exemple : l'orchestrateur du node (1,2), sur `host-b`, reçoit une requête. Il la distribue ainsi :

| Shard | Node choisi | Host |
|---|---|---|
| shard-1 | node (1,2) | `host-b` (son propre node) |
| shard-2 | node (2,3) | `host-c` |
| shard-3 | node (3,1) | `host-a` |
| shard-4 | node (4,2) | `host-b` |

C'est un tourniqueur qui part de la dup de l'orchestrateur : le shard `s` est envoyé à la dup `d(s) = ((d₀ + s − 2) mod D) + 1`, où `d₀` est la dup de l'orchestrateur (ici 2). Si le node choisi est indisponible, on passe à la dup suivante du même shard.

```mermaid
sequenceDiagram
  participant Q as Query (niveau 1)
  participant O as Orchestrateur (1,2) · host-b
  participant E12 as Engine (1,2) · host-b
  participant E23 as Engine (2,3) · host-c
  participant E31 as Engine (3,1) · host-a
  participant E42 as Engine (4,2) · host-b
  Q->>O: requête (AST typé, texte haché, vecteur, tri, page)
  O->>O: compilation : LSQ, plan, verdict
  par spread
    O->>E12: sous-requêtes TR / FTR / VR
    O->>E23: sous-requêtes TR / FTR / VR
    O->>E31: sous-requêtes TR / FTR / VR
    O->>E42: sous-requêtes TR / FTR / VR
  end
  E12-->>O: k Items filtrés, triés, hydratés
  E23-->>O: k Items filtrés, triés, hydratés
  E31-->>O: k Items filtrés, triés, hydratés
  E42-->>O: k Items filtrés, triés, hydratés
  O->>O: gather : fusion des 4 listes triées, garde les k premiers
  O-->>Q: résultat final
```

### 7.3 Gather

Les 4 réponses sont pleinement filtrées et **triées de la même façon** (par la clé de tri de la LSQ, ou par distance). Le gather est donc une simple **fusion de listes triées** : l'orchestrateur prend à chaque pas le meilleur élément en tête des 4 listes, jusqu'à avoir k résultats (§6.6).

### 7.4 Donner de la chair aux résultats

Après le gather, on a le bon ensemble d'Items, dans le bon ordre. Mais s'il ne contient que des `item_id` et des clés de tri, il n'a pas de **chair** : on ne connaît ni les attributs, ni les métadonnées, ni les tags des Items. Deux solutions :

- **Solution A** : la recherche récupère les tags et les métadonnées de chaque Item en même temps qu'elle le trouve.
- **Solution B** : ce n'est pas le rôle de la recherche. Le niveau 1 relit ensuite chaque Item par son id, soit k lectures de plus, réparties sur les shards.

**On retient la solution A.** Proposition :

1. **L'engine hydrate ses propres résultats**, juste avant de répondre, sur sa base locale. Grâce à la co-localisation (§4.2), tout ce qui concerne un Item est dans son shard.
2. **Seulement les Items qu'il renvoie** (ses k premiers après intersection), jamais tout le jeu de données de TR. Dans le cas 1, TR est la LSQ : les colonnes d'hydratation sont lues dans la même requête. Dans le cas 2, TR n'est qu'un filtre : l'hydratation est une dernière lecture sur les k `item_id` retenus.
3. **Une ligne par Item.** Le schéma `tags` garde, à côté des tables de filtre, un **document dénormalisé** par Item (`item_doc` en JSON : métadonnées et tags acceptés), réécrit à chaque écriture de l'Item. Hydrater, c'est lire k lignes par clé, sans agrégation.
4. **Projection** : la requête peut demander une liste de champs (par exemple les `extra_properties` d'un drawer) pour réduire le volume renvoyé.
5. L'engine joint aussi la référence du **chunk qui a matché**, chiffré. Le déchiffrement et le surlignage restent au niveau 1 (Query).

Réponse d'un engine, pour un Item :

```json
{
  "item_id": "i-91bc…",
  "sort": { "key": 20484 },
  "doc": {
    "name": "facture_EDF.pdf", "kind": "attachment", "mime_type": "application/pdf",
    "size": 184223, "created": 1763200000, "status": "imported",
    "tags": { "doc_type": ["FACTURE"], "amount": 142.5, "due_date": "2026-01-31" },
    "links": ["attachment_of:i-77ad…"]
  },
  "chunk": { "rank": 3, "enc": "…" }
}
```

L'orchestrateur fusionne ces documents au gather sans les relire : le résultat final est complet.

---

## 8. Dimensionnement de départ

Avec la charge de [03_architecture.md](03_architecture.md) (§14.1) : ≈ 700 000 Items et ≈ 7 millions de chunks par an.

| Topologie | Par node, au bout d'un an | Usage |
|---|---|---|
| S = 1, D = 1 | 700 000 Items, 7 M de chunks | Profil « équipe », développement |
| S = 4, D = 3 (référence) | ≈ 175 000 Items, ≈ 1,75 M de chunks | Haute disponibilité |

Les vecteurs dominent le volume : 7 M de chunks × 1 024 dimensions × 2 octets (`halfvec`) ≈ 14 Go par an, soit ≈ 3,5 Go par node avec S = 4. Chaque host portant une copie complète (§3), il stocke toujours ≈ 14 Go de vecteurs par an. Ces chiffres seront mesurés au jalon M0.

---

## 9. À définir

| # | Sujet | Question | Pistes |
|---|---|---|---|
| X1 | **Clé de répartition** | Comment un Item est-il affecté à un shard ? | `hash(item_id) mod S` (équilibré, toute recherche touche tous les shards) ou par client (une recherche ne touche qu'un shard, mais les gros clients déséquilibrent la matrice). |
| X2 | **Compilation du DFS** | Comment estimer le degré de filtrage de TR et FTR, choisir le plan et rendre le verdict (§6.5) ? | Comptage plafonné par sous-requête ; seuils à calibrer au jalon M0. |
| X3 | **Cohérence des dups** | Comment les D dups restent-elles identiques ? | Écriture par xdb sur les D nodes, ou réplication PostgreSQL native (un primaire par shard, des réplicas en lecture). |
| X4 | **Node et instance** | Un node = une base dans l'instance du host, ou une instance PostgreSQL dédiée ? | Une base par node (§4) : moins de mémoire ; une instance par node : isolation et réglages séparés. |
| X5 | **Chunks chiffrés** | Où stocker le texte chiffré à afficher ? | Dans `tags`, ou dans un schéma de stockage à part. |
| X6 | **Évolution de la topologie** | Comment passer de S = 4 à S = 6, ou ajouter une dup ? | Rééquilibrage des Items ; une nouvelle dup se remplit par copie d'une dup existante. |
| X7 | **API xdb** | Les signatures exactes des opérations listées au §8.2 de [03_architecture.md](03_architecture.md). | — |
| X8 | **Capacités à prouver (M0)** | Latence d'une recherche filtrée sur un an de données, par node et après gather. | — |

---

## 10. Observations

### 10.1 Sous-requêtes et intersection (§6)

**Ce qui tient bien**

- **Le principe est faisable.** Une requête leader lue par blocs, filtrée par `item_id`, c'est le plan « table directrice + boucle imbriquée » que PostgreSQL exécute couramment. Avec un index sur `item_id` dans chaque schéma, filtrer un bloc coûte peu.
- **La co-localisation est la clé.** Comme les trois schémas sont dans la même base, l'intersection ne sort jamais du node. Le gather reste simple : une fusion de S listes triées.
- **Le cas 1 est sûr.** C'est la requête v1, plus une condition d'existence sur `fulltext`. Un node peut même l'exécuter en **une seule requête SQL**, puisque PostgreSQL joint librement deux schémas d'une même base. La lecture par blocs reste utile surtout pour borner le coût.
- **Le gather du cas 2 est exact** grâce à la rotation commune des vecteurs d'un client : les k meilleurs globaux sont bien parmi les k meilleurs de chaque shard.

**Points de vigilance**

- **Cas 1, cas non filtrant.** Ce cas apparaît précisément quand FTR est bien plus sélective que TR. On peut alors aussi **inverser** : calculer d'abord `FTR ∩ TR` (petit ensemble), puis le trier par tag. C'est l'équivalent du plan `VR ∩ (FTR ∩ TR)` du cas 2. Ajouter ce plan au cas 1 rendrait la mise en attente rare.
- **Estimer le degré de filtrage.** Les statistiques de PostgreSQL sont imprécises sur des conditions de tags reliées par des `OR`. Un comptage plafonné (`LIMIT 10 001`) est plus fiable. Il coûte une requête de plus par shard, mais si la répartition est faite par `hash(item_id)` (X1), un seul shard suffit pour estimer.
- **Le cas 2 hérite des limites de l'index vectoriel.** Les plans `(VR ∩ X) ∩ Y` reposent sur un parcours HNSW itératif (pgvector ≥ 0.8) : l'ordre est approché et le parcours est plafonné (`max_scan_tuples`). La zone difficile reste la sélectivité intermédiaire, de 0,1 % à 5 % des Items ([dfs-2.0](dfs-2.0-doka-recherche-vectorielle.md), §3). C'est là que la mise en attente servira le plus.
- **La mise en attente coûte.** Garder une requête suspendue pendant que l'utilisateur réfléchit (curseurs ouverts, transactions) est fragile. Il est plus simple de décider **avant** l'exécution (§6.6) et de relancer la requête avec l'option choisie. Il faut aussi un budget d'exécution (nombre maximal de blocs) pour les cas que la compilation n'a pas vus : on s'arrête alors avec des résultats partiels et les mêmes choix.
- **L'API v2 doit le prévoir.** `/api/v2/search` doit pouvoir répondre « décision requise » avec la liste des choix, et accepter le choix en retour. Ce n'est pas encore dans [03_architecture.md](03_architecture.md) (§12).
- **La restriction `AND` limite le DFS.** `text ~ "…"` sous un `OR` n'est plus possible. Ça simplifie beaucoup l'exécution ; il faut l'écrire dans la spécification du DFS 2.0.
- **Pagination profonde du cas 2.** Chaque page demande S × k candidats, et le parcours vectoriel recommence de plus loin. Une limite (200 résultats, par exemple) reste raisonnable.

**Verdict** : la solution est réaliste. Le cas 1 ne présente pas de difficulté technique. Le cas 2 est faisable, mais ses performances dépendent de la qualité de l'estimation du degré de filtrage : c'est ce que le jalon M0 doit mesurer en priorité.

### 10.2 Orchestrateur, engines et hydratation (§7)

**Ce qui tient bien**

- **Le schéma est classique.** Un coordinateur qui distribue, des exécutants qui filtrent et trient localement, puis une fusion de listes triées : c'est le fonctionnement des moteurs distribués courants. Avec S = 4, le gather manipule 4 × k éléments : c'est négligeable.
- **L'hydratation par l'engine est faisable et peu coûteuse.** Pour une page de 20, on hydrate 4 × 20 = 80 Items pour en garder 20. Avec un `item_doc` par Item, chacun coûte une lecture par clé. La solution A évite au niveau 1 un second aller-retour vers tous les shards.

**Points de vigilance**

- **Le surplus d'hydratation croît avec S et k.** Les moteurs distribués font souvent l'inverse : une phase de recherche sur les seuls identifiants, puis une phase de lecture des k gagnants. Ici, une seule phase reste plus simple et suffit tant que S et k restent petits. La seconde phase reste possible plus tard, à l'intérieur d'xdb, sans rien changer pour le niveau 1.
- **Le nombre de processus.** Deux services par node, c'est 8 services par host pour une seule instance PostgreSQL. L'orchestrateur ne dépend d'aucun shard : un seul par host suffit. Un seul processus engine par host, avec un pool de connexions par base, est aussi envisageable. Le node reste l'unité logique, sans multiplier les processus.
- **La répartition par tourniqueur** déséquilibre chaque requête quand S n'est pas un multiple du nombre de hosts : dans l'exemple, `host-b` reçoit 2 sous-requêtes sur 4. Elle s'équilibre en moyenne si les requêtes arrivent sur des orchestrateurs différents. Le répartiteur placé devant xdb doit donc les faire tourner.
- **Les pannes.** Un engine qui ne répond pas dans le délai doit être relancé sur une autre dup du même shard. Un résultat auquel il manque un shard ne doit jamais être renvoyé en silence.
- **La cohérence entre dups.** Les 4 nodes interrogés sont des dups différentes. Si la réplication a du retard, un Item récent peut manquer, ou être hydraté avec d'anciens tags. Ce point dépend de X3.
- **`item_doc` duplique les tags** : une fois pour les filtres, une fois pour l'hydratation. Les deux écritures doivent se faire dans la même transaction, sur le même node : c'est facile, mais c'est une règle à tenir.
- **La pagination.** L'orchestrateur peut rester sans état si le curseur renvoyé contient la position atteinte dans chaque shard (dernière clé de tri par shard).

**Verdict** : la solution est réaliste et simple à mettre en œuvre. Les deux sujets à trancher avant le jalon M0 sont la cohérence entre dups (X3) et le nombre de processus par host.
