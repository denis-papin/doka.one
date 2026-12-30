# DFS 2.0 : recherche par tags + recherche vectorielle

*Discussion du 15 novembre 2026*

> Reprise intégrale d'une discussion avec Claude. Le langage de recherche y était appelé « DSL (Doka Search Language) » ; il est renommé ici **DFS** (Doka Filter Syntax), son nom dans le reste du projet ([doka-filter-syntax-DFS 2.0 (draft).md](<../../_ai/specs/doka-filter-syntax-DFS 2.0 (draft).md>)).

---

## 1. Intersecter recherche par tags et recherche vectorielle

**Question**

> General question about searching: I have my doka search which is based on tags on documents, it's a SQL Postgres query, sorted by a tag (search A).
>
> I would like to add a vector search feature but I find it hard to mix this vector search with tag search in term of SQL (search B).
>
> Is there a way, if we consider the 2 searches, to intersect the stream of results?
>
> To be precise, we want the most meaningful (best vector matching), but for the documents which match the search A filters (no tag ordering here).

**Réponse**

Yes, and you don't need to merge two result streams. In SQL, "the best vector matches among documents that pass search A" is one query: search A becomes the `WHERE` clause, and the vector distance becomes the `ORDER BY`. The only real difficulty is performance, specifically how the filter interacts with the vector index.

### The basic shape (pgvector)

Assuming something like `documents(id, embedding vector(n), tags text[])`, or a `document_tags` join table:

```sql
SELECT d.id, d.title, d.embedding <=> $1 AS distance
FROM documents d
WHERE <your search A filters>          -- e.g. d.tags @> ARRAY['invoice','2025']
ORDER BY d.embedding <=> $1            -- $1 = query embedding
LIMIT 20;
```

With a join table, keep the filter as a semi-join so it doesn't multiply rows:

```sql
WHERE EXISTS (SELECT 1 FROM document_tags t
              WHERE t.document_id = d.id AND t.tag = ANY($2))
```

You can also reuse your existing search A query almost as-is by wrapping it, dropping its tag `ORDER BY`:

```sql
WITH a AS MATERIALIZED (
  SELECT id FROM ...your search A query, no ORDER BY...
)
SELECT d.id, d.embedding <=> $1 AS distance
FROM documents d JOIN a USING (id)
ORDER BY distance
LIMIT 20;
```

### The catch: filter selectivity vs. the ANN index

**If search A is selective** (it returns hundreds or a few thousand docs), let Postgres apply the tag filter first through a GIN or B-tree index, then compute exact distances on that small set and sort. That gives perfect recall and is usually fast. The `MATERIALIZED` CTE above pushes the planner toward this plan.

**If search A is broad** (it matches a large share of the table), the planner will use the HNSW/IVFFlat index. ANN indexes find the nearest K first and filter afterwards, so many of those K may fail your tags and you can get fewer than 20 results. The fixes are:

- On pgvector ≥ 0.8, turn on iterative index scans, which keep walking the index until enough rows pass the filter:
  ```sql
  SET hnsw.iterative_scan = relaxed_order;  -- or strict_order
  SET hnsw.ef_search = 100;                 -- raise if recall is poor
  ```
  With `relaxed_order`, wrap the query and re-`ORDER BY distance` outside to guarantee exact ordering.
- If a few tags dominate your filters, use partial indexes (`CREATE INDEX ... USING hnsw (embedding vector_cosine_ops) WHERE 'contract' = ANY(tags)`) or partition by a coarse category.

In practice, many apps check how many docs search A matches (or let the planner decide) and choose between the exact path and the iterative-index path accordingly.

### Why not intersect in the app?

You could stream ranked vector results and keep only the IDs that are in search A's set. This works if search A's ID set is small enough to hold in memory. But you have to over-fetch from the vector side with no guarantee of enough hits, and you lose what the database already does well. The single SQL query is simpler and correct.

As a side note, if you later want to *blend* the tag relevance and the vector similarity rather than filter on tags, the usual technique is Reciprocal Rank Fusion. That's a different need from what you describe, though: yours is a filter plus a ranking, which is the case above.

---

## 2. Produits open source pour simplifier

**Question**

> Est-ce qu'il existe un produit open source qui me permettrait de gérer ce problème plus simplement ?

**Réponse**

Oui, il y a deux familles de solutions, selon que tu veux rester dans PostgreSQL ou ajouter un moteur dédié à côté.

### Rester dans PostgreSQL (le plus simple pour doka)

**pgvectorscale** (Timescale, licence PostgreSQL) est probablement ce qui colle le mieux à ton cas. Il s'ajoute à pgvector et propose un index StreamingDiskANN avec du *label-based filtering* : tu associes à chaque document un tableau de labels (tes tags convertis en entiers), et le filtrage se fait pendant le parcours de l'index, pas après. C'est exactement le problème « tags + similarité » que tu décris, sans rien changer à ton architecture.

**VectorChord** (successeur de pgvecto.rs) est une autre extension Postgres qui met l'accent sur les performances et gère bien les recherches filtrées.

**ParadeDB** est une distribution Postgres qui combine recherche plein texte BM25 et pgvector. C'est intéressant si un jour tu veux faire de la recherche hybride (mots-clés + sémantique) en plus des tags.

Avec pgvector seul, à partir de la version 0.8, les *iterative index scans* règlent déjà une bonne partie du problème. Ça vaut le coup de tester avant d'ajouter quoi que ce soit.

### Un moteur vectoriel dédié

**Qdrant** est la référence pour ce cas précis. Ses filtres sur les métadonnées (« payload ») sont intégrés au parcours de l'index HNSW, et il crée même des liens supplémentaires dans le graphe pour que les recherches très filtrées restent précises. Tu stockes tes tags dans le payload et tu fais une seule requête avec filtre + vecteur.

**Weaviate** et **Milvus** offrent des capacités comparables, mais sont plus lourds à opérer.

**Meilisearch** ou **Typesense** sont très simples à déployer. Ils proposent des filtres sur attributs, de la recherche vectorielle et de la recherche hybride. Ils sont moins pointus sur le vectoriel pur, mais très agréables à utiliser.

### Avis

Un moteur externe t'oblige à synchroniser deux sources de vérité : chaque ajout, modification ou retag d'un document doit être répercuté. Ce coût est souvent sous-estimé. Pour doka, je commencerais donc par **pgvector ≥ 0.8 avec iterative scan**, puis je passerais à **pgvectorscale** si les performances ou la précision ne suffisent pas avec des filtres très sélectifs. Qdrant ne devient pertinent que si le volume ou les besoins de recherche dépassent ce que Postgres gère confortablement (plusieurs dizaines de millions de vecteurs, par exemple).

Les fonctionnalités de ces projets évoluent vite, donc vérifie la doc de la version courante avant de choisir, notamment pour le filtrage par labels de pgvectorscale.

---

## 3. Quand le filtre A est volumineux

**Question**

> Si l'on revient à la solution PG pure, c'est-à-dire :
>
> ```sql
> WITH a AS MATERIALIZED (
>   SELECT id FROM ...your search A query, no ORDER BY...
> )
> SELECT d.id, d.embedding <=> $1 AS distance
> FROM documents d JOIN a USING (id)
> ORDER BY distance
> LIMIT 20;
> ```
>
> Dans le cas où « a » est sélective, pas de problème, mais si « a » a un gros volume de données, je ne vois pas comment le moteur PG va s'en sortir efficacement.

**Réponse**

Tu as raison : avec cette forme, si `a` est volumineux, Postgres ne peut pas s'en sortir efficacement. Le `MATERIALIZED` force le plan « filtre d'abord », donc Postgres calcule la distance pour **chaque** ligne de `a`, puis trie. C'est un scan exact, en O(taille de `a` × dimension), et l'index HNSW n'est jamais utilisé, puisque le tri porte sur le résultat d'une jointure.

Ordre de grandeur (très approximatif, ça dépend du matériel et de la dimension) : quelques dizaines de milliers de vecteurs, ça passe en quelques dizaines de ms. Avec des centaines de milliers ou des millions, on monte à la seconde ou plus.

### La bonne nouvelle : le cas « gros `a` » est le cas facile pour l'index

Si `a` couvre une grande partie de la table, la plupart des voisins que l'index HNSW renvoie passent aussi ton filtre. Il suffit donc d'inverser la stratégie : parcourir l'index par distance et filtrer au fil de l'eau. Pour ça, le filtre doit être dans le `WHERE` sur `documents`, pas dans une jointure avec un CTE matérialisé :

```sql
SET LOCAL hnsw.iterative_scan = relaxed_order;  -- pgvector >= 0.8
SET LOCAL hnsw.ef_search = 100;

WITH r AS MATERIALIZED (
  SELECT d.id, d.embedding <=> $1 AS distance
  FROM documents d
  WHERE EXISTS (SELECT 1 FROM document_tags t
                WHERE t.document_id = d.id AND t.tag = ANY($2))
     -- ou : d.tags @> $2
  ORDER BY d.embedding <=> $1
  LIMIT 20
)
SELECT * FROM r ORDER BY distance;  -- réordonne car relaxed_order
```

Ici, Postgres lit les candidats dans l'ordre de l'index et vérifie l'`EXISTS` pour chacun, via un index sur `document_tags`. Avec l'iterative scan, il continue à parcourir l'index tant qu'il n'a pas 20 résultats, dans la limite de `hnsw.max_scan_tuples` (20 000 par défaut). Le `MATERIALIZED` sert ici à autre chose : il fige les 20 résultats avant de les réordonner.

### Choisir entre les deux formes

| Taille de `a` | Forme | Pourquoi |
|---|---|---|
| petit | CTE `a` matérialisé + distance exacte | précis, rapide car peu de lignes |
| grand | `WHERE` sur `documents` + HNSW iterative scan | l'index trouve vite 20 candidats qui passent le filtre |

Le plus fiable est de laisser l'application décider, avec un comptage plafonné qui reste bon marché :

```sql
SELECT count(*) FROM (SELECT 1 FROM ...search A... LIMIT 10001) s;
```

Au-delà d'un seuil (à calibrer, par exemple 10 000), tu utilises la forme index, sinon la forme exacte. Tu peux aussi écrire uniquement la forme `WHERE`, sans CTE `a`, et laisser le planner choisir. pgvector 0.8 a amélioré son estimation des coûts, mais les estimations de sélectivité sur des filtres de tags sont souvent imprécises, d'où l'intérêt de décider côté application.

### La vraie zone difficile : la sélectivité intermédiaire

Le cas problématique est celui où `a` représente, disons, 0,1 % à 5 % d'une grosse table. Dans cette zone, `a` est trop gros pour un scan exact rapide, et trop petit pour que l'index trouve vite des candidats valides : l'iterative scan doit parcourir beaucoup de lignes, et peut atteindre `max_scan_tuples` avant d'avoir ses 20 résultats. Les leviers possibles :

- augmenter `hnsw.max_scan_tuples` et `ef_search`, en acceptant de la latence en plus ;
- créer des **index partiels** pour les tags fréquents (`... WHERE tags @> '{contrat}'`) ;
- réduire le coût du scan exact avec `halfvec` (moitié moins de mémoire) et le parallélisme ;
- passer à **pgvectorscale** et son filtrage par labels intégré à l'index, qui vise précisément ce cas.

Mesure d'abord la distribution réelle de tes requêtes de recherche A : si elles tombent presque toujours dans les zones « petit » ou « grand », les deux formes ci-dessus suffisent.

---

## 4. Mots-clés, racinisation et multilinguisme

**Question**

> J'ai prévu dans la requête A de faire aussi des critères par mots-clés, basés sur des phonèmes de la langue de la recherche, par exemple : « mange » peut trouver « mangera », etc.
>
> 1. Ce système est un problème quand on a plusieurs langues.
> 2. Est-ce que c'est encore utile de faire cela si on a une recherche par embedding ?

**Réponse**

D'abord une précision de vocabulaire : trouver « mangera » à partir de « mange », ce n'est pas de la phonétique, c'est de la **racinisation** (*stemming*) ou de la **lemmatisation**. On ramène les mots à une racine commune (« mang »). La phonétique (Soundex, Metaphone), c'est autre chose : retrouver « Dupond » à partir de « Dupont », par exemple. Dans Postgres, la racinisation, c'est la recherche plein texte native : `to_tsvector('french', texte)` et `websearch_to_tsquery('french', 'mange')`, qui s'appuient sur les règles Snowball de chaque langue.

### 1. Le problème des langues multiples

Oui, c'est un vrai problème, à plusieurs niveaux.

- **Côté documents**, il faut connaître la langue de chaque document pour le raciniser correctement. La solution classique est de détecter la langue à l'indexation (avec une bibliothèque comme lingua ou fastText), de la stocker dans une colonne `regconfig`, puis d'indexer avec `to_tsvector(lang, texte)` dans une colonne générée, avec un index GIN.
- **Côté requête**, c'est plus délicat : la détection de langue sur une requête de deux ou trois mots est peu fiable. Les contournements habituels sont d'utiliser la langue de l'interface utilisateur, ou de construire la requête dans plusieurs configurations et de les combiner avec OR.
- **Le cross-langue est impossible** : une requête « eat » ne trouvera jamais un document français contenant « mange ». La racinisation ne traverse pas les langues.
- **Les documents mixtes** (un document qui mélange français et anglais, par exemple) sont mal gérés quoi qu'il arrive.

Il existe aussi une alternative indépendante de la langue : `pg_trgm`, la similarité par trigrammes. Elle tolère les variantes et les fautes de frappe sans aucune notion de langue, mais elle est moins précise que la racinisation.

### 2. Est-ce encore utile avec les embeddings ?

La recherche par mots-clés, oui. La racinisation elle-même, beaucoup moins.

Les embeddings couvrent déjà ce que la racinisation apporte. « mange », « mangera », « repas » et « eat » sont proches dans l'espace vectoriel, et avec un modèle multilingue (multilingual-e5 ou bge-m3, par exemple), le problème des langues disparaît en grande partie.

Les embeddings restent en revanche faibles sur certains cas où les mots-clés sont meilleurs :

- les **termes exacts** : noms propres, références (« facture F-2024-0193 »), codes, numéros, acronymes ;
- les **mots rares ou spécifiques** à ton domaine, que le modèle connaît mal ;
- les **requêtes d'un seul mot**, où l'embedding est peu discriminant ;
- le besoin de **comprendre pourquoi** un document remonte : avec des mots-clés, l'utilisateur voit le terme qui correspond.

C'est pour ça que la pratique courante est la **recherche hybride** : mots-clés et vecteurs combinés. Mais si tu adoptes les embeddings, tu peux simplifier la partie mots-clés : une correspondance exacte ou peu transformée (configuration `simple` de Postgres, sans racinisation, et éventuellement `pg_trgm` pour les fautes de frappe) suffit souvent. Les embeddings se chargent du sens, des variantes et des langues ; les mots-clés se chargent de la précision.

### Un point d'architecture à surveiller

Dans ton schéma actuel, la recherche A est un **filtre** : un document qui ne contient pas le mot-clé est exclu. Pour les tags, c'est logique. Pour les mots-clés, c'est souvent trop strict : un document très pertinent qui emploie un synonyme disparaîtrait des résultats.

L'approche habituelle est de garder les tags comme filtre, mais d'utiliser les mots-clés comme **signal de classement**. On fait les deux recherches (plein texte et vectorielle) sur les documents qui passent le filtre de tags, puis on fusionne les deux classements avec le *Reciprocal Rank Fusion*. Un document qui sort bien dans les deux classements remonte en tête, et un document qui n'apparaît que dans l'un des deux reste trouvable.

---

## 5. Filtre d'inclusion

**Question**

> Tu dis que « Dans ton schéma actuel, la recherche A est un filtre » mais c'est un filtre d'inclusion, je veux les documents qui sont inclus dans le résultat de la recherche A.

**Réponse**

Oui, c'est bien ce que je voulais dire : un filtre d'inclusion et un filtre d'exclusion, c'est la même opération vue des deux côtés. Garder les documents inclus dans le résultat de A revient à écarter tous les autres.

Ma remarque portait sur une conséquence de ce choix quand on met des **mots-clés** dans A. Prenons une recherche avec le tag `contrat` et le mot-clé « résiliation » :

- A ne contient que les documents tagués `contrat` **et** contenant « résiliation » (ou ses variantes) ;
- la recherche vectorielle ne classe que ces documents-là ;
- un contrat qui parle de « rupture anticipée » ou de « fin de l'engagement », sans jamais employer le mot « résiliation », n'est pas dans A. Il n'apparaîtra donc jamais, même si son embedding est le plus proche de la requête.

C'est peut-être exactement le comportement voulu. Tout dépend de ce que le mot-clé signifie pour l'utilisateur :

- **Une contrainte explicite** : « je veux les documents qui contiennent ce mot », par exemple dans un champ de recherche avancée dédié. Dans ce cas, le mettre dans A est correct, comme pour les tags.
- **Une description de ce qu'il cherche** : une saisie en texte libre du type « résiliation de contrat ». Dans ce cas, le mot-clé dans A est trop strict, puisqu'il exclut justement les documents que la recherche vectorielle est là pour trouver (synonymes, reformulations, autres langues). Il vaut mieux garder dans A uniquement les tags, et utiliser le texte de la requête à la fois pour la recherche vectorielle et comme signal de classement plein texte, fusionnés par RRF.

Une combinaison classique consiste à garder les deux : un champ « doit contenir » optionnel qui alimente A, et une saisie libre qui sert au classement.

---

## 6. Le plein texte doit-il invalider la recherche vectorielle ?

**Question**

> Oui je comprends ta remarque et oui c'est bien le comportement que j'imaginais au départ : si je mets « résiliation » comme mot plein texte, les autres documents sont exclus. Mais quand j'avais eu cette idée je ne prévoyais pas d'inclure les embeddings. C'est aussi pour cela que je ne sais pas trop comment orienter Doka.
>
> On pourrait imaginer que si un utilisateur utilise la recherche plein texte, cela invalide la recherche vectorielle ?

**Réponse**

On peut, mais ce n'est pas recommandé, parce que les deux ne sont pas en concurrence. Même quand l'utilisateur impose un mot-clé, il reste un problème à résoudre : **dans quel ordre afficher les documents qui le contiennent ?** S'il y en a 300 qui contiennent « résiliation », il faut bien les classer, et la similarité vectorielle avec la requête est justement un bon critère de classement. Le plein texte décide **quels** documents sont retenus, la recherche vectorielle décide **dans quel ordre**.

Trois options pour orienter Doka :

**1. Deux modes exclusifs** (« recherche exacte » ou « recherche sémantique »). Simple à implémenter et à expliquer, mais l'utilisateur doit choisir le bon mode à l'avance, sans savoir lequel donnera de meilleurs résultats. Acceptable pour une première version, mais probablement à revoir plus tard.

**2. Le plein texte comme filtre, le vectoriel comme tri.** L'idée de départ, avec les embeddings pour le classement. Si l'utilisateur saisit un mot-clé, seuls les documents qui le contiennent sont retenus, classés par pertinence sémantique. Sans mot-clé, tous les documents qui passent les tags sont classés par pertinence sémantique. Cohérent et prévisible.

**3. Une seule barre de recherche, avec un opérateur pour rendre un terme obligatoire.** Par défaut, le texte saisi sert au classement hybride (vectoriel et plein texte fusionnés par RRF), sans rien exclure. Si l'utilisateur met un terme entre guillemets, `"résiliation"`, il devient obligatoire et alimente le filtre A. `websearch_to_tsquery` de Postgres comprend déjà la syntaxe des guillemets et du `-` pour exclure un terme.

L'option 3 semble la meilleure direction : elle correspond aux habitudes des moteurs de recherche web, n'impose aucun choix de mode, et garde le filtre strict pour ceux qui le veulent. Les tags restent des filtres.

Pour avancer progressivement, l'option 2 est un bon premier pas : elle ne remet rien en cause, et passer à l'option 3 consiste surtout à ajouter le classement plein texte et la fusion RRF.

---

## 7. Le DFS de Doka

**Question**

> Dans Doka, pour l'instant, je n'ai implémenté que la recherche sur les tags (même si les phonèmes sont dans la BDD), et cette recherche se base sur une expression DFS (Doka Filter Syntax) :
>
> ```
> ( age > 18 AND contrat == false ) OR ( color in [BLUE,RED] )
> ```
>
> Ce DFS est transformé en requête SQL.

**Réponse**

Ton DFS est un **langage de filtre** : il produit un booléen par document (inclus ou non). Ça se compile naturellement en `WHERE`, et c'est exactement la recherche A.

La recherche vectorielle n'est pas un prédicat : elle ne dit pas si un document est inclus ou non, elle mesure à quel point il est proche de la requête. Elle devrait donc rester un **paramètre à côté** du DFS, comme le font Elasticsearch (« filter context » et « query context ») et Meilisearch (`filter` et `q`) :

```
recherche = {
  filter: ( age > 18 AND contrat == false ) OR ( color in [BLUE,RED] ),   -- DFS → WHERE
  query:  "résiliation anticipée du bail"                                  -- texte libre → classement
}
```

Le SQL généré a toujours la même forme : `WHERE <DFS compilé> ORDER BY embedding <=> embed(query) LIMIT n`, avec le même choix entre CTE matérialisé et iterative scan selon la sélectivité.

### Le plein texte, lui, a sa place dans le DFS

La présence d'un mot est un vrai prédicat, qu'on peut ajouter comme opérateur :

```
( contrat == true AND text ~ "résiliation" ) OR color in [BLUE,RED]
```

`text ~ "..."` se compile en `d.tsv @@ websearch_to_tsquery(d.lang, '...')`. C'est l'option 2, intégrée proprement : le mot-clé obligatoire s'exprime dans le filtre, et le champ `query` gère le classement. Pour aller vers l'option 3, le texte de `query` alimente aussi un classement plein texte fusionné par RRF, sans toucher au DFS.

### À déconseiller

Un prédicat vectoriel du type `similar("bail") > 0.8` dans le DFS. Les seuils de similarité sont instables (ils varient selon le modèle, la longueur des textes et la langue), un utilisateur ne peut pas raisonner dessus, et ce prédicat empêche l'usage de l'index HNSW, qui trouve les k plus proches voisins mais ne sait pas filtrer par seuil.

### Point à surveiller côté SQL

Avec des `OR` entre conditions sur des tags différents, la sélectivité du filtre est difficile à estimer pour le planner, et c'est ce qui conditionne le choix entre scan exact et index HNSW. Le comptage plafonné côté application devient d'autant plus utile : compiler le DFS une fois, compter, puis choisir la forme de requête.

---

## 8. Syntaxe pour intégrer la requête vectorielle au DFS

**Question**

> Ce que tu décris dans ton dernier paragraphe, c'est exactement ce que je fais déjà pour optimiser la requête SQL A pendant sa fabrication.
>
> Pour ce qui est de ne pas inclure la recherche vectorielle dans le DFS, pourquoi pas ? On pourrait avoir une syntaxe très spéciale, par exemple :
>
> ```
> ( contrat == true AND text ~ "résiliation" ) OR color in [BLUE,RED]  +  "résiliation anticipée du bail"
> ```

**Réponse**

Ce qui compte, ce n'est pas que le vectoriel soit hors de la chaîne de caractères, c'est qu'il soit hors de l'**arbre booléen**. Si le parser produit une structure du type `{ filter: <AST>, query: "..." }`, peu importe la syntaxe de surface.

Le `+` est cependant un choix risqué :

- **la précédence** : rien n'indique visuellement que `+` s'applique à toute l'expression et pas seulement à `color in [BLUE,RED]` ;
- **les conflits futurs** : si de l'arithmétique est ajoutée un jour (`age + 5 > 18`), le `+` sera déjà pris ;
- **les habitudes** : chez Google, `+terme` signifiait historiquement « terme obligatoire », l'inverse de ce qu'on veut exprimer.

### Une idée : en faire une clause de tri

La recherche A d'origine était **triée par un tag**. La similarité vectorielle n'est qu'un critère de tri parmi d'autres, d'où une syntaxe en deux clauses, à la SQL :

```
( contrat == true AND text ~ "résiliation" ) OR color in [BLUE,RED]
SORT BY meaning("résiliation anticipée du bail")
```

et, avec le même mécanisme :

```
contrat == true SORT BY date DESC
contrat == true SORT BY age ASC
```

Avantages :

- sémantique explicite : le filtre sélectionne, le tri ordonne, sans ambiguïté de précédence ;
- unification du tri par tag existant et du nouveau tri sémantique dans une seule clause ;
- place pour les évolutions : tri hybride (`SORT BY meaning("...") + text("...")`, compilé en RRF) ou tri secondaire (`SORT BY meaning("..."), date DESC`) ;
- les deux parties restent optionnelles : filtre seul, `SORT BY meaning(...)` seul sur toute la base, ou les deux.

Le nom `meaning` n'est qu'un exemple : `similar`, `semantic` ou `near` marchent aussi, tant que le mot exprime une proximité de sens et non une correspondance exacte.

Côté interface, la plupart des utilisateurs auront sans doute deux champs (filtres et barre de recherche libre). Le DFS complet sert surtout aux utilisateurs avancés et aux appels d'API, et c'est pour eux que la clarté de la syntaxe compte le plus.

---

## 9. DFS 2.0 😎

**Question**

> Oui j'aime bien l'idée du SORT BY, c'est du DFS 2.0 😎

**Réponse**

Quelques détails à prévoir en l'implémentant :

- **La grammaire** reste simple : `requête := filtre? (SORT BY critère ("," critère)*)?`. Le filtre et le tri sont optionnels, mais il en faut au moins un.
- **Le tri par défaut**, sans `SORT BY` : définir un ordre stable (date décroissante, par exemple), pour que deux exécutions de la même requête donnent le même résultat.
- **`meaning()` comme critère secondaire** a peu de sens : une distance vectorielle n'a quasiment jamais d'ex-aequo, donc tout ce qui vient après est ignoré. Autoriser `meaning()` uniquement en premier critère, ou prévenir l'utilisateur.
- **L'embedding de la requête** est calculé à la compilation. Le mettre en cache par texte : les mêmes recherches reviennent souvent, et c'est l'appel le plus coûteux de la chaîne.
- **La pagination** : avec `meaning()`, paginer par `OFFSET` fonctionne mais devient coûteux pour les pages lointaines avec l'index HNSW. Les utilisateurs dépassent rarement les premières pages d'une recherche sémantique, donc une limite (200 résultats, par exemple) est raisonnable.
