#!/usr/bin/env sh
# Fails when the translation files are out of date with the sources or a translation is missing.
# Uses $LUPDATE, or Qt's lupdate.
set -eu
cd "$(dirname "$0")/../apps/linux"

if [ -z "${LUPDATE:-}" ]; then
  LUPDATE=$(command -v lupdate6 || command -v lupdate || echo /usr/lib/qt6/bin/lupdate)
fi
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

status=0
for language in de en; do
  file=i18n/elea_$language.ts
  cp "$file" "$scratch/"
  options="-no-obsolete -locations none -source-language en -target-language $language"
  if [ "$language" = en ]; then
    options="$options -pluralonly"
  fi
  # shellcheck disable=SC2086
  "$LUPDATE" -silent $options src qml -ts "$scratch/elea_$language.ts"
  if ! cmp -s "$file" "$scratch/elea_$language.ts"; then
    echo "$file is out of date; run lupdate and translate the new texts:"
    diff -u "$file" "$scratch/elea_$language.ts" || true
    status=1
  fi
  if grep -q 'type="unfinished"' "$file"; then
    echo "$file has unfinished translations"
    status=1
  fi
done
exit $status
