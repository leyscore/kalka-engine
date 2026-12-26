# Kalka Engine : mode d’emploi de la bibliothèque

Exemples dans `examples/` : `hello.rs` (la plus simple), `une.rs` (une page), `vif.rs` et `edits.rs` (modifications), `lire.rs` (styles et lettres), `svg.rs` (export du texte), `seul.rs` (un seul élément).

```rust
// Dans un fil avec une grande pile : std::thread::Builder::new().stack_size(kalka_engine::STACK)
let e = kalka_engine::Engine::new(|url| documents.get(url).cloned()); // Option<Vec<u8>>
let mut p = kalka_engine::Page::open(&e, html, "kalka://cadre/12", 390.0, 844.0);
p.paint(x, y, 512, 512, zoom, &mut rgba); // x, y en pixels de l'image agrandie ; RGBA prémultiplié, transparent hors du dessin
```

## Moteur et page

- `Engine` : un par fil, avec ses pages. Les fichiers de police du système et les polices de page décodées sont partagés entre tous les fils.
  - `kalka_engine::builtin(octets)` ajoute une police livrée avec l'app, avant la première page.
  - `e.provide(url, octets)` : ressource arrivée après coup. `e.sweep()` : oublie images et polices inutilisées.
- Lecture : `root`, `children`, `parent`, `name`, `attr`, `text`, `query`, `query_all`, `html`, `missing` (adresses sans réponse), `content_size`.
- `set_ground(rgba)` : couleur sous la page, utile aux verres dépolis et aux fusions. `resize(w, h)`.

## Photos

- Une photo n'est décodée qu'à la taille où elle est vue. Les pixels sont communs à tous les `Engine` du programme et limités à 256 Mo : au-delà, les grands les plus anciens partent d'abord, puis les petits niveaux. `kalka_engine::set_photo_budget(octets)` change la limite, `kalka_engine::photo_bytes()` dit où on en est.
- `Engine::with(|url| -> Option<kalka_engine::Data>)` remplace `Engine::new` quand les contenus ne sont pas des `Vec<u8>` : `Data::file(chemin)` laisse la photo sur le disque et la relit au décodage (le plus léger), `Data::from(Arc<[u8]>)` partage des octets sans copie, `Data::new(x)` prend tout `AsRef<[u8]> + Send + Sync`. `provide` accepte aussi tout cela.
- `Data::lazy(nom, longueur, |n| …)` : une photo rangée dans une archive, lue à chaque décodage. `nom` doit désigner l'archive, sa version et l'entrée (deux contenus de même nom et de même longueur sont tenus pour identiques) ; la fonction rend les `n` premiers octets ou davantage, tous pour `usize::MAX`, et peut être appelée de n'importe quel fil.
- Quand toutes les photos ouvertes dépasseraient la moitié de la limite, un JPEG vu en petit est décodé directement à la moitié, au quart ou au huitième, sans passer par l'image entière.
- Un fichier donné par `Data::file` puis modifié : rappeler `provide` avec un nouveau `Data::file`.
- La même photo reçue par plusieurs moteurs n'est gardée et décodée qu'une fois, même si chacun apporte sa copie.

## Modifier

- `keep(true)` sur la page en cours d'édition : prépare les modifications rapides (plus de mémoire, à éteindre avec `keep(false)`).
- `set_attr`, `remove_attr`, `set_style(nœud, "propriété", "valeur")`, `set_text`, `insert_html(parent, avant, html)`, `remove`, `move_to(nœud, parent, avant)`. Rien n'est recalculé avant `update`.
- `update()` : applique tout d'un coup et rend les zones de la page à repeindre. Toujours l'appeler avant `paint` ou une lecture.
- Les numéros de nœuds ne changent pas quand d'autres nœuds sont ajoutés ou retirés.

## Places

- `boxes()` : ordre de peinture ; `node`, `kind` (`Element`, `Pseudo`, `Text`), `rect` avant transformation, `matrix` vers la page (3 × 3, par lignes), `clip`. Un élément sur plusieurs lignes ou colonnes donne plusieurs morceaux, un texte un morceau par ligne (`node` : le nœud texte). `visibility: hidden` n'y est pas.
- `rects(nœud)` : les rectangles d'un élément dans la page, transformations comprises.
- `bounds(nœud)` : le rectangle qui entoure un élément, comme `getBoundingClientRect` (colonnes, légende d'un tableau et blocs dans une boîte en ligne compris). C'est celui à prendre pour un cadre de sélection.
- `ink()` : étendue dessinée, ombres comprises, sans le fond de page.
- `hit(x, y)`, `hit_all(x, y)` : du plus haut au plus bas, `pointer-events: none` respecté.
- `lines(nœud) -> Vec<Trait>` : où est chaque lettre d'un élément ou d'un nœud texte. Un `Trait` par ligne, par nœud texte et par sens d'écriture.
  - `node`, `from`, `to` : nœud texte et caractères (comptés en `char`) couverts.
  - `rect`, `matrix` : place avant transformation, puis matrice vers la page.
  - `xs` : `to - from + 1` positions du curseur, à partir du début du rectangle ; elles décroissent quand `rtl`. `vertical` : elles suivent la hauteur.
  - Une ligne vide donne un morceau sans caractère ; un élément sans texte donne la place du curseur.

## Styles

- `style(nœud, "propriété") -> Option<String>` : valeur calculée, comme `getComputedStyle` (`None` : propriété inconnue ou élément sans boîte). `styles(nœud, &["…", "…"])` : plusieurs d'un coup.
- `box_styles(i, &["…"])` : les mêmes valeurs pour le morceau numéro `i` de `boxes()`, pseudo-éléments compris (`::before`, `::after`, `::marker`).
- Différences voulues : les marges et positions `auto` restent `auto`, les pistes de grille restent comme écrites.

## Export

- `text_runs() -> Vec<Ligne>` : tout le texte, dans l'ordre de peinture, un élément par morceau de ligne de même style.
- `svg_text_runs() -> Vec<Ligne>` : la même chose pour les `<text>` des SVG du document, par nœud et par style. `x`, `y` et `axes` de chaque lettre suivent le tracé, `matrix` mène à la page, `after` range le texte avec son SVG. `color` est le remplissage s'il est uni, transparent sinon (dégradé, motif). Les textes repris par `<use>` n'y sont pas.
- Pour un `<text>` SVG, `lines` donne un `Trait` par lettre : `rect` = `[0, haut, avance, hauteur]` dans le repère de la lettre, `matrix` de ce repère à la page (viewBox, transformations, rotation sur le tracé), `xs` = 0 et l'avance (partagée si la lettre couvre plusieurs caractères, inversée si `rtl`). Une lettre hors du tracé est absente. Un texte vide donne un `Trait` vide à l'endroit de sa première lettre, avec comme `node` l'élément à remplir (`text`, `tspan` ou `textPath`). Exemple : `examples/svgtexte.rs`.
  - `node`, `text` (après `text-transform` et blancs réduits), `rect`, `baseline`, `matrix`, `clip`, `family` (réellement utilisée), `size`, `weight`, `italic`, `color`, `letter_spacing`, `underline`, `overline`, `strike` (couleur du trait s'il y en a un), `shape`.
  - `after` : ce morceau vient après les `after` premières boîtes de `boxes()`.
  - `letters` : `font` (petit numéro), `glyph`, `x`, `y`, `advance`, `axes` (matrice 2 × 2 de la lettre), `text` représenté.
- `letter(font, glyph) -> Option<Forme>` : `Contour { path, bold }` ou `Image { png, rect }` pour les emojis en couleur, en 1/1000 de corps, y vers le bas. Le penché synthétique est dans le contour ; `bold` est l'épaisseur d'un trait à ajouter autour (0 le plus souvent).
- `font_family(font)`. Les numéros de police ne valent que pour cette page.
- `ink_of(nœud) -> [x, y, largeur, hauteur]` : étendue d'un seul élément avec ce qu'il contient. Largeur nulle s'il ne dessine rien.
- `paint_node(nœud, x, y, w, h, zoom, &mut rgba)` : peint un seul élément, à sa place dans la page, mêmes mesures que `paint`. Ni le reste de la page, ni les découpes, l'opacité, les filtres et les masques de ses parents. Leurs transformations restent.
- `paint_box(i, x, y, w, h, zoom, &mut rgba)` : peint le morceau `i` de `boxes()` seul (ombres, fond, bordure, contour, image ou SVG), sans son texte ni ses enfants, sans opacité, filtre, découpe ni masque. Transformations comprises.

## Masques de calques

`-kalka-mask: alpha | luminance | outline` sur un élément en fait un masque : il garde sa place mais ne se peint plus, et ses frères suivants (dans le même parent, jusqu'au prochain masque) ne se voient qu'à travers lui. `none` par défaut, non héritée.

- `alpha` : son opacité. `luminance` : sa luminosité multipliée par son opacité. `outline` : ses formes à plein, sans compter l'opacité ni les couleurs transparentes à moitié ; un élément vide compte par son contour arrondi.
- Le masque et les masqués peuvent être tournés, arrondis, en texte ou en SVG. Un masque en `display: none` ou `visibility: hidden` ne masque rien. Un texte posé directement dans le parent, sans élément, n'est pas masqué.
- `update()` rend les zones justes quand le masque bouge, change ou disparaît. `boxes()` et `hit` montrent toujours le masque et les masqués en entier.
- `paint_node` d'un élément masqué ou d'un masque le montre sans masque ; d'un parent, avec ses masques. `paint_box` : jamais de masque.

## Trous pour ce qui se dessine derrière la page

`-kalka-hole: open` sur un élément efface tout ce qui est peint avant lui dans sa boîte de bordure (coins arrondis et découpes des parents compris) au lieu de peindre son fond. Ses ombres, sa bordure et ses enfants se peignent normalement. `none` par défaut, non héritée.

- `holes() -> &[Trou]` : les trous réellement ouverts, dans l'ordre du document. `node` ; `rect` avant transformation, calé sur les pixels CSS comme le fond ; `matrix` vers la page ; `radii` (horizontal, vertical, depuis le coin haut gauche dans le sens horaire) ; `clip`, zone de la page où il reste visible ; `round`, le parent arrondi qui le découpe aussi (`rect`, `radii`, `matrix`), s'il y en a un. `seen()` donne le rectangle de la page à couvrir.
- Un élément demandé mais absent de `holes()` peint son fond habituel. C'est le cas si lui ou un parent a une opacité, un filtre, un mélange, un masque, un `clip-path` ou un verre dépoli, si deux parents arrondis ou un parent tourné le découpent, si ses coins ont une autre forme que `round` ou `square`, s'il est en `inline`, coupé entre des colonnes, une partie de tableau (cellule comprise), `html` ou `body`.
- `paint_under(nœud, x, y, w, h, zoom, &mut rgba)` : comme `paint`, arrêté juste avant cet élément. Les trous peints avant lui y restent des trous.
- `update()` rend les bonnes zones quand un trou s'ouvre, bouge ou se ferme. `paint_node` et `paint_box` peignent le fond habituel, sans trou.
- La couleur de `set_ground` est effacée aussi, sauf si la page a des mélanges (`mix-blend-mode`).

## Limites connues

- Un élément à l'intérieur d'un SVG ne se peint pas seul : prendre le `<svg>`.
- Texte caché par des points de suspension : ses lettres sont au bord du texte visible.
- Le contenu d'un champ de saisie n'a pas de nœud texte : `text_runs` donne le champ lui-même.
- `ink` et `ink_of` peuvent oublier quelques pixels de soulignés très décalés, d'accents d'emphase et de SVG qui débordent : ajouter une petite marge.
- Seul, un verre dépoli (`backdrop-filter`) n'a rien à flouter derrière lui.
