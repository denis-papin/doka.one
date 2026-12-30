# Revue de l'architecture « The Spirit Within » (v0.2)

> Relecture de [03_architecture.md](03_architecture.md) du 2026-11-15, comparée au code de `main` (routes des services, `doka-cli`, schémas PG, specs `_ai/F0001` → `F0007`).
> Les points sur Vespa n'ont pas été testés : ils sont à confirmer au jalon M0.

## 1. Couverture des fonctionnalités de Doka actuel

**Verdict : presque tout est prévu.** Clients, login, clés, upload/download, Items avec ou sans fichier, tags typés, DFS (F0001 → F0007), recherches sauvegardées, suivi d'upload, extraction Tika et indexation plein texte ont tous un équivalent en v2. La v2 ajoute même la recherche plein texte, que la v1 indexe mais n'expose pas.

Ce qui manquait ou restait flou. Ces six points sont **tranchés** dans [03_architecture.md](03_architecture.md) v0.3, §2.1 :

| # | Fonction v1 | État dans la v0.2 | Décision (2026-11-15) |
|---|---|---|---|
| C1 | `GET file-server/list/:pattern` (`doka-cli file list`) | Aucun équivalent. `name_norm` existait dans le schéma, mais le DFS ne filtre que sur les tags. | **n°11** : paramètre `name=` sur `/items` et `/search`, avec le joker `%`. |
| C2 | Nom et tags donnés par l'utilisateur au dépôt (`upload/:item_info`, puis `POST /item {name, file_ref, properties}`) | `POST /units` ne disait pas comment passer un nom ou des tags. | **n°12** : partie `meta` optionnelle `{name, tags}`, posée comme tags acceptés sur l'Item principal. |
| C3 | Tri par tag (`order_tag`, F0004) | `sort=` était prévu, mais trier sur la valeur d'une clé de map n'est pas direct dans Vespa. | **n°13** : champ `tags_sort` et profil `sort_by_tag`. Reste un **[PoC]** de M0. |
| C4 | `build_query` : `matching_item_count`, `condition_stats`, `extra_properties` | Le `drawer` ne gardait que le filtre, le tri et les regroupements. | **n°14** : description, `extra_properties` et tri conservés ; comptage à la demande ; statistiques par condition abandonnées. |
| C5 | Tag de type `link` | Annoncé au §3, mais aucune map dans le schéma et aucune règle DFS. | **n°15** : valeur texte dans `tags_link`, filtrable par `==`. |
| C6 | Aperçus (table `preview`) | Blob « aperçu » cité au §4, aucun service ne le produisait. La v1 ne l'implémente pas non plus. | **n°16** : hors périmètre de la v2. |

Les cinq questions ouvertes du §18 sont tranchées par les décisions n°17 à 21. Il reste une action pour le titulaire du compte : demander l'accord ZDR à Anthropic.

Les incohérences (§2) et les limitations (§3) ci-dessous ne sont **pas encore traitées**.

## 2. Incohérences dans le document

| # | Où | Incohérence | Piste |
|---|---|---|---|
| I1 | §1 principe 4, §8.2, §10 | « Vespa est une projection » est faux. Les tags acceptés, l'état de revue, les `tag_definition`, les drawers, les utilisateurs et surtout les **`customer_key`** n'existent que dans Vespa. Perdre Vespa, c'est perdre les clés, donc tout le contenu de Garage. Le document n'a aucune stratégie de sauvegarde. | Sauvegarder le cluster `system`, et journaliser les actions utilisateur (tags, revue) dans Garage. |
| I2 | §8.2 | « Un champ = un écrivain » n'est pas tenu. Les `tags_*` sont écrits par Tag Generation (déterministes), par l'API (utilisateur) et par le Split (migration). `status` est écrit par Status, mais `imported` et `deleted` viennent de l'API, sans événement `item.reviewed`. Les Items virtuels sont écrits par l'API sur les champs du Split. | Ajouter `item.reviewed`, et reformuler la règle par clé de map plutôt que par champ. |
| I3 | §9.1 | Les tags déterministes sont « posés dès `item.created` », mais les métadonnées Tika n'existent qu'après `item.extracted`. Le §6.1 dit qu'Extract écrit les « méta Tika », le tableau des écrivains ne les cite pas. | Deux temps : en-têtes à `item.created`, métadonnées Tika à `item.extracted`. |
| I4 | §9.2 | Tag Generation attend `item.embedded` et lit `chunks/`, alors que la sélection de texte (début, fin, morceaux répartis) n'a besoin que de `text/`. | Déjà discuté et reporté : consommer `item.extracted`. |
| I5 | §6.2, §9.3 | Items sans texte (photo sans OCR, Item virtuel) : rien ne dit si `item.chunked` et `item.embedded` sont publiés avec 0 chunk. Sinon, Tag Generation et Status ne se déclenchent jamais. Les « étapes requises » par `kind` ne sont pas définies. | Publier les événements même à vide, et définir les étapes requises par `kind`. |
| I6 | §5.3 | Le sous-email « réalise naturellement » la règle *Find the original email* : vrai seulement pour une PJ `message/rfc822`. Un transfert ou une citation dans le corps n'a pas les mêmes octets que l'original. | Rapprocher par `Message-ID` et `References`. |
| I7 | §5.3 | Le même email reçu par deux utilisateurs a des en-têtes `Received` différents : il donne deux Units et deux Items, alors que ses PJ sont dédoublonnées. | Identifiant d'email fondé sur `Message-ID` (+ checksum du corps). |
| I8 | §16, §8.2 | « Lexèmes et embeddings au même grain » : `bm25(chunks_lex)` note le champ entier, et `closest(embedding)` ne donne que le chunk sémantique. En mode `lexical`, le document ne dit pas quel extrait afficher. | Query re-cherche dans les chunks déchiffrés, ou `elementSimilarity` **[PoC]**. |
| I9 | §13, §14.2 | La liste des `jti` révoqués est « en mémoire de l'API », mais le profil haute disponibilité a 2 réplicas. | Diffuser les révocations par un topic. |
| I10 | §1 principe 5, §11.2 | « Seule exception : Claude » est trop fort : les valeurs de tags, les noms et les en-têtes d'email (objet, expéditeur) sont en clair dans Vespa. C'est comme en v1, mais la phrase est fausse. | Reformuler le principe. |
| I11 | divers | `status` n'a pas la valeur `deleted`. Le tenseur est fixé à `x[1024]` alors que `multilingual-e5-base` fait 768. Le stockage (≈ 100 Go/an) ignore les copies : Unit, blobs, `text/`, `chunks/`, `chunks_enc`. | Corrections de détail. |

## 3. Limitations et risques

Classés du plus important au moins important.

| # | Limitation | Conséquence | Piste |
|---|---|---|---|
| L1 | **Mode streaming avec un groupe par client.** Un client de 20 utilisateurs, c'est ≈ 700 000 Items et 7 millions de chunks par an dans un seul groupe, que chaque requête parcourt en entier. | ≈ 14 Go de vecteurs à lire par requête sémantique au bout d'un an (7 M × 2 Ko). Le streaming est pensé pour de petits groupes. | M0 doit tester avec un an de données. Plan B : mode indexé + HNSW + filtre `customer`, ce qui réécrit le §8. |
| L2 | **Aucun droit par utilisateur.** Les boîtes mail sont personnelles, mais tout Item est visible par les 20 utilisateurs du client. Le dédoublonnage fusionne aussi la même PJ entre utilisateurs. | Problème de confidentialité interne. Pas de route de gestion des utilisateurs, ni de configuration des boîtes IMAP (où sont stockés leurs identifiants ?). | Champ `owner` / visibilité sur l'Item, routes `/users` et `/connectors`. |
| L3 | **Charge de revue.** Tout Item passe par `to_review` : ≈ 2 000 par jour, soit ≈ 100 par utilisateur. | La boîte « à valider » déborde, l'état `imported` perd son sens. | Sans proposition → `imported` direct ; validation en lot ; `auto_accept_above` activé sur les tags sûrs. |
| L4 | **Suppression.** Le Unit, immuable dans Garage, contient toujours l'Item supprimé. | Un retraitement le ressuscite ; une étape en retard peut recréer le document ; le RGPD demande de purger aussi le Unit. | Marqueur de suppression (*tombstone*) consulté par le Split et les écritures conditionnelles. |
| L5 | **Course au dédoublonnage.** Deux Units qui portent la même PJ sont traités en parallèle (partitions différentes). | Double création, double traitement, double appel à Claude. | Création conditionnelle dans Vespa ; `unit_ids` et `links` en opérations d'ajout. |
| L6 | **Le contenu fait l'identité.** Un même fichier ne peut exister qu'une fois, avec un seul nom et un seul jeu de tags. | Deux Items v1 qui pointent le même fichier fusionnent : le critère « comptages identiques » de M4 peut échouer. L'identifiant d'un Item virtuel n'est pas défini. | Décider si c'est voulu ; sinon identité = contenu + contexte. |
| L7 | **Pas d'intégrité référentielle sur les tags.** Les Items portent les tags par nom. | Renommer ou supprimer une `tag_definition`, ou retirer une valeur de `predef_values`, impose de réécrire tous les Items en tâche de fond. | Définir ces opérations (interdites, ou sagas). |
| L8 | **Rotation de clé.** Les identifiants, les lexèmes et la rotation des vecteurs dérivent de la DEK. | Changer la DEK d'un client oblige à tout réindexer. Pas de version de clé sur les champs. | Ajouter `key_version`, ou assumer « pas de rotation ». |
| L9 | **Document Item non atomique.** Pendant un re-découpage, `chunks_enc` est nouveau alors que `chunks_lex` et `embedding` sont encore anciens. | Extraits faux pendant la fenêtre. | Ignorer en recherche les Items dont les jeux de chunks diffèrent. |
| L10 | **Pagination profonde.** `page`/`size` sur 700 000 Items. | Vespa limite l'offset (1 000 par défaut). | Curseur (*continuation*) pour les listes. |
| L11 | **Coût d'un réindexage.** Recalculer un an d'embeddings (7 M de chunks) sur CPU prend plusieurs jours. | Changer de modèle d'embedding est une opération lourde. | Prévoir un GPU ponctuel. |
| L12 | **Surface d'exposition.** Huit services, Tika et le serveur d'embeddings voient le texte en clair et reçoivent les clés. | Plus large qu'en v1. | Clés à durée courte, par service. |
| L13 | **Complexité d'exploitation.** Vespa, Garage, Redpanda, Tika, embeddings et douze services pour ≈ 1 Unit par minute. | Lourd pour une petite équipe. | Le binaire « all-in-one » aide ; le garder comme cible principale. |
