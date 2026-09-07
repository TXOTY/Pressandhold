# Deploying the site

The site is `docs/` — plain static files, no build step, no framework. It works
on any static host. These are the specifics for Cloudflare Pages, which is what
the extra files in `docs/` are shaped for.

## Why Cloudflare and not GitHub Pages

This repo is set up for Cloudflare Pages. There is no GitHub Pages workflow,
deliberately: running both would put the same content on two addresses, which
splits the links people share and gives search engines a duplicate to reconcile.

Cloudflare wins here for three reasons that are not marketing. It honours
`_headers`, so the Content-Security-Policy below actually applies — GitHub Pages
ignores that file completely. It honours `_redirects`, so `/download` works. And
it puts the site on your own domain without the apex-record gymnastics GitHub
Pages needs.

If you ever want GitHub Pages instead, the workflow is in the history:
`git log --diff-filter=D -- .github/workflows/pages.yml`.

## Cloudflare Pages, connected to GitHub

Dashboard → **Workers & Pages** → **Create** → **Pages** → **Connect to Git**.

| Setting | Value |
| --- | --- |
| Framework preset | None |
| Build command | *(leave empty)* |
| Build output directory | `docs` |
| Root directory | `/` |
| Node version | *(not needed)* |

That is the whole configuration. Every push to `main` redeploys; pull requests
get their own preview URL.

**Set the placeholders first.** `scripts/bootstrap-github.sh` rewrites `__REPO__`
and `__SITE__` throughout the tree. Pass your final hostname as the second
argument so the canonical URL, the sitemap, the social-card URLs and the JSON-LD
all point at the right place:

```sh
scripts/bootstrap-github.sh you/pressandhold pressandhold.example.com
```

Picked the wrong one, or moving later? `scripts/set-site-host.sh <old> <new>`
rewrites all of them together and rebuilds the header.

Deploying with `__SITE__` still in the files is the one mistake that is annoying
to undo, because the wrong canonical URL will have been crawled.

## Or without Git, from your machine

```sh
npm install -g wrangler
wrangler login
wrangler pages deploy docs --project-name pressandhold
```

Useful for a first look before wiring up the repo. The same `_headers` and
`_redirects` apply.

## A custom domain

Pages project → **Custom domains** → **Set up a domain**.

- **Domain already on Cloudflare:** it creates the `CNAME` itself. Nothing else
  to do, and the apex works because Cloudflare flattens it.
- **Domain elsewhere:** either move the nameservers to Cloudflare, or add a
  `CNAME` to `<project>.pages.dev` — which for an apex record means your
  registrar must support CNAME flattening or ALIAS records. Many do not, which
  is usually the moment people move the nameservers.

TLS is issued automatically. Once the custom domain answers, turn on **Redirect
to primary domain** (or add a bulk redirect) so `<project>.pages.dev` doesn't
stay live as a second copy of the site.

## What is in `docs/` and why

| File | Purpose |
| --- | --- |
| `index.html` | The whole site. Self-contained apart from Google Fonts. |
| `404.html` | Served automatically by Cloudflare Pages on a miss. |
| `_headers` | Security headers and cache policy. **Generated — see below.** |
| `_redirects` | `/download`, `/security`, `/source` and friends. |
| `og.png` | Social preview card, 1200×630. Regenerate with `scripts/make-og-image.py`. |
| `apple-touch-icon.png`, `site.webmanifest` | Home-screen icon on iOS and Android. |
| `robots.txt`, `sitemap.xml` | Crawling. Both carry the site host. |
| `ARCHITECTURE.md`, `CONTRIBUTING.md` | For GitHub, not for the web. `robots.txt` excludes them from indexing; they are served as plain text if anyone asks. |

## The Content-Security-Policy is generated, not written

The page keeps its JavaScript inline, so the CSP names each inline block by
SHA-256 hash instead of allowing `'unsafe-inline'`. That means **the header is a
function of the page**: edit `index.html` and the checked-in hashes stop
matching, and the browser silently refuses to run the demo — the page still
looks fine, the keycap just stops responding.

So after any edit to `index.html`:

```sh
python3 scripts/csp-headers.py
```

CI runs `python3 scripts/csp-headers.py --check` and fails the build if you
forget. There is also an end-to-end check that serves the page with its own
headers, drives the hold interaction in headless Chromium, and asserts the field
ends up reading `café` — the point being that a broken CSP fails the build rather
than the visitor.

`style-src` does allow `'unsafe-inline'`. Inline style attributes can't be
hashed without `'unsafe-hashes'`, and with no user-controlled content on the
page there is nothing for a style injection to arrive through. Scripts are where
the policy earns its keep.

## Analytics, if you want them

Cloudflare Web Analytics is free, needs no cookies, and collects no personal
data — which matters more than usual for a project whose pitch is "this program
sees every key you press and does nothing with it". Enable it in the Pages
project rather than pasting the beacon snippet into the page: doing it in the
dashboard keeps the CSP hashes valid, and pasting it by hand will break them.

If you add it, say so on the page. A privacy claim that turns out to have an
asterisk is worse than no claim.
