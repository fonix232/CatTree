#!/bin/sh
# Compiler-compatible baseline, with an explicit package-build opt-in.
set -eu
if [ -r packaging/alpha-release ]; then
    CATTREE_ALPHA=$(cat packaging/alpha-release)
    export CATTREE_ALPHA
fi
case "${1:-}" in
    build|test) verb=$1 ;;
    *) echo 'Usage: cargo.sh build|test' >&2; exit 2 ;;
esac
set -- "$verb" --release --frozen --target-dir target
case "$verb" in
    build) set -- "$@" --package cattree ;;
    test) set -- "$@" --workspace ;;
esac
case ${CATTREE_NATIVE_ATRAC9:-0} in
    0) ;;
    1) set -- "$@" --features cattree/native-atrac9 ;;
    *) echo 'CATTREE_NATIVE_ATRAC9 must be 0 or 1' >&2; exit 2 ;;
esac
if [ "$verb" = test ]; then
    # Shell stub tests create and execute fixtures. Avoid concurrent forks
    # inheriting an open write descriptor and making exec briefly return ETXTBSY.
    set -- "$@" -- --test-threads=1
fi
exec cargo "$@"
