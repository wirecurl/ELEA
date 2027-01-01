#!/usr/bin/env sh
# Cargo runs the tests through this. Those of crates that no change touches are only built, as leaving the crates out
# would build what they share with the others anew.
set -eu
case " $ELEA_TESTED_CRATES " in
  *" $CARGO_PKG_NAME "*) exec "$@" ;;
esac
