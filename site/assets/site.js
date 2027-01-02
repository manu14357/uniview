// The website works without this. Here are only the search, the filters, the copy buttons,
// and which place of a page is on the screen.
(() => {
  const all = (selector, from = document) => [...from.querySelectorAll(selector)];

  // ── Pictures fade in ──
  for (const picture of all('.shot img[loading="lazy"]')) {
    const show = () => picture.classList.add('is-there');
    if (picture.complete) show();
    else for (const event of ['load', 'error']) picture.addEventListener(event, show, { once: true });
  }

  // ── Copy ──
  const addCopy = (place, textOf) => {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'copy';
    button.textContent = 'Copy';
    button.setAttribute('aria-live', 'polite');
    let timer;
    button.addEventListener('click', async () => {
      const text = textOf();
      const isDone = await navigator.clipboard.writeText(text).then(
        () => true,
        () => false,
      );
      button.textContent = isDone ? 'Copied' : 'Not possible';
      clearTimeout(timer);
      timer = setTimeout(() => (button.textContent = 'Copy'), 1600);
    });
    place.append(button);
  };
  for (const block of all('[data-code]')) addCopy(block.querySelector('.code-head'), () => block.querySelector('pre').textContent);
  for (const line of all('.install')) addCopy(line, () => line.querySelector('code').textContent);

  // ── What is wider than the window can be moved with the keys ──
  const wide = all('.code pre, .table');
  const measure = () => {
    for (const element of wide) {
      if (element.scrollWidth > element.clientWidth) element.tabIndex = 0;
      else element.removeAttribute('tabindex');
    }
  };
  addEventListener('resize', measure);
  measure();

  // ── Filters ──
  const plain = (text) => text.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '');
  for (const filter of all('[data-filter]')) {
    const field = filter.querySelector('input');
    const status = filter.querySelector('[role="status"]');
    const groups = all(filter.dataset.filter).map((group) => ({
      group,
      lines: all('li, tbody tr', group).map((line) => ({ line, text: plain(`${line.textContent} ${line.dataset.words ?? ''} ${group.querySelector('h2, h3').textContent}`) })),
    }));
    const usual = status.textContent;
    const apply = () => {
      const words = plain(field.value).split(/\s+/).filter(Boolean);
      let count = 0;
      for (const { group, lines } of groups) {
        let isAny = false;
        for (const { line, text } of lines) {
          const fits = words.every((word) => text.includes(word));
          line.hidden = !fits;
          isAny ||= fits;
          count += fits;
        }
        group.hidden = !isAny;
      }
      status.textContent = !words.length ? usual : count ? `${count} found` : 'Nothing found. Try another word.';
    };
    field.addEventListener('input', apply);
    field.addEventListener('keydown', (event) => {
      if (event.key !== 'Escape' || !field.value) return;
      field.value = '';
      apply();
    });
    // The browser keeps what was typed when somebody comes back.
    if (field.value) apply();
  }

  // ── Where the reader is ──
  for (const nav of all('.here nav, .jumps')) {
    const links = all('a', nav);
    const places = links.map((link) => document.getElementById(decodeURIComponent(link.hash.slice(1))));
    let now = -1;
    let isWaiting = false;
    const look = () => {
      isWaiting = false;
      const isEnd = innerHeight + scrollY >= document.documentElement.scrollHeight - 4;
      const at = isEnd && nav.closest('.here') ? places.length - 1 : places.findLastIndex((place) => place.getBoundingClientRect().top < innerHeight * 0.3);
      if (at === now) return;
      links[now]?.removeAttribute('aria-current');
      links[at]?.setAttribute('aria-current', 'true');
      now = at;
      const list = nav.querySelector('ul');
      if (links[at] && list.scrollWidth > list.clientWidth) list.scrollTo({ left: links[at].offsetLeft - list.clientWidth / 2 + links[at].offsetWidth / 2 });
    };
    addEventListener(
      'scroll',
      () => {
        if (!isWaiting) requestAnimationFrame(look);
        isWaiting = true;
      },
      { passive: true },
    );
    look();
  }

  const side = document.querySelector('.side');
  const current = side?.querySelector('[aria-current]');
  if (current && side.scrollHeight > side.clientHeight) side.scrollTop = current.offsetTop - side.clientHeight / 2;

  // ── The search of the docs ──
  const opener = document.querySelector('[data-search]');
  if (!opener) return;
  let sections;
  const load = async () => {
    if (location.protocol !== 'file:') return (await fetch('../search.json')).json();
    return new Promise((resolve, reject) => {
      const script = document.createElement('script');
      script.src = '../assets/search.js';
      script.onload = () => resolve(window.siteSearch);
      script.onerror = reject;
      document.head.append(script);
    });
  };

  const dialog = document.createElement('dialog');
  dialog.className = 'search';
  dialog.setAttribute('aria-label', 'Search the docs');
  dialog.innerHTML =
    '<input type="text" role="combobox" aria-expanded="true" aria-controls="found" aria-label="Search the docs" placeholder="Search the docs" autocomplete="off" spellcheck="false" /><ul id="found" role="listbox" aria-label="Found"></ul><p role="status"></p>';
  document.body.append(dialog);
  const [field, list, status] = dialog.children;
  let at = 0;

  const marked = (text, words) => {
    const piece = document.createDocumentFragment();
    const any = new RegExp(`(${words.map((word) => word.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')})`, 'gi');
    for (const [index, part] of text.split(any).entries()) {
      if (index % 2) piece.append(Object.assign(document.createElement('mark'), { textContent: part }));
      else piece.append(part);
    }
    return piece;
  };
  const scoreOf = ({ title, heading, text }, words) => {
    let sum = 0;
    for (const word of words) {
      const [inTitle, inHeading, inText] = [title, heading, text].map((place) => plain(place).indexOf(word));
      if (inTitle < 0 && inHeading < 0 && inText < 0) return 0;
      sum += (inHeading === 0 ? 12 : inHeading > 0 ? 8 : 0) + (inTitle === 0 ? 7 : inTitle > 0 ? 5 : 0) + (inText >= 0 ? 1 : 0);
    }
    // The beginning of a page comes before its parts.
    return sum + (heading ? 0 : 3);
  };
  const choose = (next) => {
    const lines = [...list.children];
    lines[at]?.setAttribute('aria-selected', 'false');
    at = lines.length ? (next + lines.length) % lines.length : 0;
    lines[at]?.setAttribute('aria-selected', 'true');
    lines[at]?.scrollIntoView({ block: 'nearest' });
    if (lines[at]) field.setAttribute('aria-activedescendant', lines[at].id);
    else field.removeAttribute('aria-activedescendant');
  };
  const go = (line) => {
    if (!line) return;
    dialog.close();
    location.href = line.dataset.address;
  };
  const search = () => {
    const words = plain(field.value).split(/\s+/).filter(Boolean);
    const found = words.length
      ? sections
          .map((section) => ({ section, score: scoreOf(section, words) }))
          .filter(({ score }) => score)
          .sort((a, b) => b.score - a.score)
          .slice(0, 12)
      : [];
    list.replaceChildren(
      ...found.map(({ section: { page, title, group, heading, id, text } }, index) => {
        const line = document.createElement('li');
        line.id = `found-${index}`;
        line.setAttribute('role', 'option');
        line.setAttribute('aria-selected', 'false');
        line.dataset.address = id ? `${page}#${id}` : page;
        const name = document.createElement('strong');
        name.append(marked(heading || title, words));
        const where = document.createElement('small');
        where.textContent = ` ${heading ? title : group === 'Library' ? 'React library' : group}`;
        name.append(where);
        const near = plain(text).indexOf(words[0]) - 40;
        const from = near > 0 ? text.indexOf(' ', near) + 1 : 0;
        const sample = document.createElement('span');
        sample.append(marked(`${from ? '…' : ''}${text.slice(from, from + 160)}`, words));
        line.append(name, sample);
        line.addEventListener('pointermove', () => at !== index && choose(index));
        line.addEventListener('click', () => go(line));
        return line;
      }),
    );
    list.hidden = !found.length;
    at = 0;
    choose(0);
    status.textContent = !words.length ? 'Type what you are looking for. Arrow keys choose, Enter opens.' : found.length ? '' : 'Nothing found. Try another word.';
    status.hidden = !status.textContent;
  };
  const open = async () => {
    if (dialog.open) return;
    dialog.showModal();
    field.select();
    status.textContent = 'Loading…';
    try {
      sections ??= await load();
      search();
    } catch {
      status.textContent = 'The search could not be loaded.';
    }
  };
  field.addEventListener('input', () => sections && search());
  field.addEventListener('keydown', (event) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (step) choose(at + step);
    else if (event.key === 'Enter') go(list.children[at]);
    else return;
    event.preventDefault();
  });
  dialog.addEventListener('click', (event) => event.target === dialog && dialog.close());
  opener.addEventListener('click', open);
  addEventListener('keydown', (event) => {
    const isTyping = event.target.closest?.('input, textarea, select');
    if ((event.key === '/' && !isTyping && !event.ctrlKey && !event.metaKey && !event.altKey) || (event.key.toLowerCase() === 'k' && (event.ctrlKey || event.metaKey))) {
      event.preventDefault();
      open();
    }
  });
})();
