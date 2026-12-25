'use strict';

/* Liens : tout vient de config.js. */
{
  const { depot = '', telechargements = {} } = window.VORTEX ?? {};
  const base = depot.trim().replace(/\/+$/, '');
  for (const lien of document.querySelectorAll('[data-github]')) {
    if (base) lien.href = base;
    else {
      lien.setAttribute('aria-disabled', 'true');
      lien.append(lien.classList.contains('bouton') || lien.classList.contains('lien-github') ? ' (bientôt)' : ', bientôt en ligne');
    }
  }
  const noms = { macos: 'macOS', windows: 'Windows', linux: 'Linux' };
  for (const bouton of document.querySelectorAll('[data-telecharger]')) {
    const systeme = bouton.dataset.telecharger;
    const choix = telechargements[systeme];
    const adresse = typeof choix === 'string' ? choix : choix && base ? `${base}/releases/latest` : '';
    if (adresse) {
      bouton.href = adresse;
      bouton.textContent = `Télécharger pour ${noms[systeme]}`;
      bouton.closest('li').querySelector('[data-attente]')?.remove();
    } else bouton.setAttribute('aria-disabled', 'true');
  }
}

/* Mise en mouvement. */
{
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const calme = matchMedia('(prefers-reduced-motion: reduce)');
  const borne = (x) => Math.min(1, Math.max(0, x));
  const mix = (a, b, t) => a + (b - a) * t;
  const doux = (t) => t * t * (3 - 2 * t);

  /** Arc de 270°, comme dans le logo. `r` et `trait` en pixels. */
  const arc = (r, trait, tour = 0.75) => {
    const NS = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(NS, 'svg');
    const c = document.createElementNS(NS, 'circle');
    svg.setAttribute('width', r * 2);
    svg.setAttribute('height', r * 2);
    const attributs = { cx: r, cy: r, r, 'stroke-width': trait, pathLength: 1, 'stroke-dasharray': `${tour} 1` };
    for (const [k, v] of Object.entries(attributs)) c.setAttribute(k, v);
    svg.append(c);
    return svg;
  };

  const ouverture = $('.ouverture');
  const scene = $('.scene');
  const cadre = $('.fenetre-heros img');
  const accroche = $('.accroche');
  const arrivee = $('.arrivee');
  const eclats = $$('.eclat').map((el) => ({
    el,
    a: (+el.dataset.a * Math.PI) / 180,
    d: +el.dataset.d,
    z: +el.dataset.z,
    l: +el.dataset.l,
    ratio: el.getAttribute('height') / el.getAttribute('width'),
  }));
  const mobiles = $$('[data-v]').map((el) => ({ el, v: +el.dataset.v }));
  const colis = $('.colis');
  const tons = $$('section[data-ton]');
  const barre = $('.barre');
  const spirales = [];
  const lignes = $$('[data-h]').map((el) => ({ el, v: +el.dataset.h }));
  const jauges = [];

  let L, H, etroit, haut, pas, dep, arr, limites, rangee;

  function mesurer() {
    L = document.documentElement.clientWidth;
    H = scene.clientHeight;
    etroit = L <= 860 || L <= H;
    pas = Math.max(L, H) / 100;

    // Fenêtre : penchée au départ, à plat et centrée à l'arrivée.
    const large = Math.min(L * 0.88, (H - 236) * 1.6, 1240);
    cadre.style.width = `${large}px`;
    dep = etroit
      ? { x: L * 0.5, y: H * 0.8, s: Math.min(1, (L * 0.8) / large) }
      : { x: L * 0.735, y: H * 0.55, s: (L * 0.44) / large };
    arr = { x: L / 2, y: H / 2 + 50, s: 1 };
    dep.l = large;

    for (const e of eclats) {
      e.large = pas * e.l * (etroit ? (L / H < 0.7 ? 0.95 : 0.8) : 1);
      e.el.style.width = `${e.large}px`;
    }

    // Spirales
    spirales.length = 0;
    for (const zone of $$('.anneaux')) {
      const u = (etroit ? H * 0.95 : pas * 100) / 100;
      const arcs = [12, 22, 32.5, 43.5, 55, 67].map((r, i) => {
        const svg = arc(r * u, u * 4.6);
        spirales.push({ svg, repere: zone.closest('section'), base: i * -34, vitesse: 0.11 / (1 + i * 0.35) });
        return svg;
      });
      zone.replaceChildren(...arcs);
    }
    const u = Math.min(L, 1500) / 100;
    $('.cadran').replaceChildren(
      ...[10, 19, 28.5, 38.5].map((r, i) => {
        const svg = arc(r * u, u * 3.8);
        spirales.push({ svg, repere: $('.coffre'), base: i * 62, vitesse: (i % 2 ? -0.12 : 0.12) / (1 + i * 0.3) });
        return svg;
      }),
    );

    // Jauges : les valeurs de la capture, du processeur au disque presque plein.
    const zone = $('.jauges');
    const m = zone.parentElement.clientWidth / 100;
    jauges.length = 0;
    zone.replaceChildren(
      ...[[34.5, 0.234], [39.5, 0.583], [44.5, 0.388], [49.5, 0.79]].flatMap(([r, valeur], i) => {
        const fond = arc((r - 2) * m, 2.6 * m, 1);
        const plein = arc((r - 2) * m, 2.6 * m, 0);
        plein.firstChild.setAttribute('class', valeur > 0.75 ? 'plein alerte' : 'plein');
        jauges.push({ trait: plein.firstChild, valeur, retard: i * 0.09 });
        return [fond, plein];
      }),
    );
    for (const l of lignes) l.large = l.el.offsetWidth;
    const defile = $('.defile').getBoundingClientRect();
    rangee = defile.top + scrollY + defile.height / 2;
    jauges.y = zone.getBoundingClientRect().top + scrollY;

    // Positions naturelles, sans les transformations.
    const y0 = scrollY;
    for (const m of mobiles) {
      m.el.style.transform = '';
      const r = m.el.getBoundingClientRect();
      m.y = r.top + y0 + r.height / 2;
    }
    for (const s of spirales) s.y = s.repere.getBoundingClientRect().top + y0;
    const r = colis.parentElement.getBoundingClientRect();
    limites = { y: r.top + y0, l: r.width, h: r.height };
    haut = tons.map((s) => [s.getBoundingClientRect().top + y0, s.dataset.ton]);
  }

  function dessiner(y, sx, sy) {
    const fige = calme.matches;
    const course = ouverture.offsetHeight - H;
    const p = fige || course <= 0 ? 0 : borne(y / course);

    if (y < ouverture.offsetHeight) {
      const t = doux(borne(p / 0.72));
      const cx = mix(dep.x, arr.x, t);
      const cy = mix(dep.y, arr.y, t);
      const s = mix(dep.s, arr.s, t);
      const reste = 1 - t;
      cadre.style.transform =
        `translate(${cx}px,${cy}px) translate(-50%,-50%) perspective(1600px) ` +
        `rotateY(${reste * (etroit ? 0 : -13) + sx * 3 * reste}deg) rotateX(${reste * 7 - sy * 3 * reste}deg) rotateZ(${reste * (etroit ? -3 : 2)}deg) scale(${s})`;

      // Les éclats suivent la spirale et disparaissent derrière la fenêtre.
      for (const e of eclats) {
        const k = borne((p * 1.75 * (0.8 + e.z * 0.25)) / 1);
        const angle = e.a + k * k * 3.6;
        const rayon = e.d * pas * (1 - doux(k)) * (etroit ? 0.62 : 0.5);
        const ex = cx + Math.cos(angle) * rayon * (etroit ? 0.72 : 1.12) + sx * 26 * e.z * (1 - k);
        const ey = cy + Math.sin(angle) * rayon * (etroit ? 0.95 : 0.92 * Math.min(1, H / 62 / pas)) + sy * 20 * e.z * (1 - k);
        e.el.style.transform = `translate(${ex}px,${ey}px) translate(-50%,-50%) rotate(${k * 70}deg) scale(${mix(1, 0.2, doux(k))})`;
        e.el.style.visibility = k >= 0.999 ? 'hidden' : '';
      }
      const parti = borne(p / 0.3);
      accroche.style.translate = `0 ${-parti * 140}px`;
      accroche.style.opacity = 1 - parti;
      accroche.style.visibility = parti >= 1 ? 'hidden' : '';
      const venu = borne((p - 0.66) / 0.14);
      arrivee.style.opacity = venu;
      arrivee.style.translate = `0 ${(1 - venu) * 40}px`;
      const zone = $('.scene .anneaux');
      zone.style.left = `${cx}px`;
      zone.style.top = `${cy}px`;
      zone.style.scale = 1 + p * 0.35;
    }

    for (const s of spirales) s.svg.style.transform = `rotate(${s.base + (fige ? 0 : (y - s.y) * s.vitesse)}deg)`;

    const force = fige ? 0 : etroit ? 0.45 : 1;
    const milieu = y + innerHeight / 2;
    for (const m of mobiles) {
      const ecart = m.y - milieu;
      if (Math.abs(ecart) < innerHeight * 1.6) m.el.style.transform = `translate3d(0,${(-ecart * m.v * -force).toFixed(1)}px,0)`;
    }

    // Noms des outils : chaque ligne traverse l'écran à l'opposé de la précédente, d'un bout à l'autre.
    for (const l of lignes) {
      const part = 0.5 + borne((milieu - rangee) / (innerHeight * 0.9) + 0.5) * l.v - l.v * 0.5;
      l.el.style.transform = fige ? '' : `translate3d(${(20 + part * (L - l.large - 40)).toFixed(1)}px,0,0)`;
    }

    for (const g of jauges) {
      const t = fige ? 1 : doux(borne((milieu + innerHeight * 0.42 - jauges.y) / (innerHeight * 0.45) - g.retard));
      g.trait.setAttribute('stroke-dasharray', `${(g.valeur * t).toFixed(4)} 2`);
      g.trait.style.opacity = t > 0.002 ? 1 : 0;
    }

    // Le fichier passe du panneau de gauche à celui de droite.
    const f = fige ? 0.55 : doux(borne((milieu - limites.y - limites.h * 0.12) / (limites.h * 0.62)));
    const x = Math.min(mix(0.2, 0.68, f) * limites.l, limites.l - colis.offsetWidth);
    const h = (0.32 - Math.sin(f * Math.PI) * 0.1 + f * 0.17) * limites.h;
    colis.style.transform = `translate(${x}px,${h}px) rotate(${Math.sin(f * Math.PI) * -7}deg)`;
  }

  function teinter() {
    let ton = 'indigo';
    for (const [y, t] of haut) if (scrollY + 40 >= y) ton = t;
    if (barre.dataset.ton !== ton) barre.dataset.ton = ton;
  }

  // Le rendu rattrape le défilement en douceur, puis s'arrête.
  let y = scrollY, sx = 0, sy = 0, vx = 0, vy = 0, image = 0, avant = 0;
  function boucle(instant) {
    // Même douceur à 60 ou 120 images par seconde, et sur une machine lente.
    const duree = Math.min(200, avant ? instant - avant : 16);
    avant = instant;
    const libre = !calme.matches;
    y = libre ? mix(y, scrollY, 1 - Math.exp(-duree / 95)) : scrollY;
    sx = libre ? mix(sx, vx, 1 - Math.exp(-duree / 200)) : 0;
    sy = libre ? mix(sy, vy, 1 - Math.exp(-duree / 200)) : 0;
    const fini = Math.abs(y - scrollY) < 0.3 && Math.abs(sx - vx) + Math.abs(sy - vy) < 0.004;
    if (fini) y = scrollY;
    dessiner(y, sx, sy);
    image = fini || !libre ? 0 : requestAnimationFrame(boucle);
    if (!image) avant = 0;
  }
  const relancer = () => { image ||= requestAnimationFrame(boucle); };
  const refaire = () => { mesurer(); y = scrollY; dessiner(y, sx, sy); teinter(); };

  addEventListener('scroll', () => { teinter(); relancer(); }, { passive: true });
  if (matchMedia('(hover: hover) and (pointer: fine)').matches)
    addEventListener('pointermove', (e) => {
      if (calme.matches || scrollY > innerHeight * 2) return;
      vx = (e.clientX / L - 0.5) * 2;
      vy = (e.clientY / H - 0.5) * 2;
      relancer();
    }, { passive: true });
  // Sur mobile, la barre d'adresse change la hauteur sans arrêt : seule la largeur compte.
  let largeur = 0;
  new ResizeObserver(() => {
    largeur = document.documentElement.clientWidth;
    refaire();
  }).observe(document.body);
  addEventListener('resize', () => { if (largeur !== document.documentElement.clientWidth || !matchMedia('(pointer: coarse)').matches) refaire(); });
  calme.addEventListener('change', refaire);
  refaire();
}
