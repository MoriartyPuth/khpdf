#!/usr/bin/env bash
# Builds the site and publishes it to the gh-pages branch (GitHub Pages, "deploy from a
# branch"), then asks GitHub to build Pages. Run from a clean, pushed main.
# Needs: the build.sh prerequisites, and gh logged in with push access.
set -euo pipefail
cd "$(dirname "$0")/.."
repo="MoriartyPuth/khpdf"
rev="$(git rev-parse --short HEAD)"

./web/build.sh

out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
cp -R web/www/. "$out/"
touch "$out/.nojekyll"
(
  cd "$out"
  git init -q -b gh-pages
  git add -A
  git -c user.name="$(git -C "$OLDPWD" config user.name)" \
      -c user.email="$(git -C "$OLDPWD" config user.email)" \
      commit -q -m "Site build from main $rev"
  git push -q -f "https://github.com/$repo.git" gh-pages
)

# A push alone may not start a Pages build, so request one explicitly.
gh api -X POST "repos/$repo/pages/builds" --silent
echo "Published $rev. Live in a minute at https://moriartyputh.github.io/khpdf/"
