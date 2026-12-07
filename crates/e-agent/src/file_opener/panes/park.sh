dir=${E_FILE_OPENER_SPEC%/*}
ready=$dir/ready
handoff=$dir/handoff
retire=$dir/retire
leave_reserve() {
    rm -rf -- "$dir"
    unset E_FILE_OPENER_SPEC E_FILE_OPENER_SESSION E_FILE_OPENER_BINARY
    exec "$BASH" -i
}
printf '%s\n' 'e editor reserve. Press a key to take over this shell.'
printf '%s' "$$" > "$ready" || exit 1
while :; do
    if IFS= read -rsn 1 -t .03 || read -t 0; then
        leave_reserve
    fi
    if [[ -f $retire ]]; then
        pane=$("$HERDR_BIN_PATH" pane get "$HERDR_PANE_ID") || leave_reserve
        tab=$("$HERDR_BIN_PATH" tab get "$HERDR_TAB_ID") || leave_reserve
        if [[ $pane == *'"tab_id":"'"$HERDR_TAB_ID"'"'* && $tab == *'"label":"e editor reserve"'* && $tab == *'"pane_count":1,'* && $tab == *'"focused":false'* ]] && ! read -t 0; then
            rm -rf -- "$dir"
            exit 0
        fi
        leave_reserve
    fi
    if [[ -f $handoff ]]; then
        HERDR_TAB_ID=$(<"$handoff")
        export HERDR_TAB_ID
        if read -t 0; then leave_reserve; fi
        exec "$E_FILE_OPENER_BINARY" --internal-file-opener-pane
    fi
done
