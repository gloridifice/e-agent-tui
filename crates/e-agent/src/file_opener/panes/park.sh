dir=${EAGENT_FILE_OPENER_SPEC%/*}
ready=$dir/ready
handoff=$dir/handoff
retire=$dir/retire
leave_reserve() {
    rm -rf -- "$dir"
    unset EAGENT_FILE_OPENER_SPEC EAGENT_FILE_OPENER_SESSION EAGENT_FILE_OPENER_BINARY EAGENT_FILE_OPENER_OWNER_PID
    exec "$BASH" -i
}
printf '%s\n' 'e editor reserve. Press a key to take over this shell.'
printf '%s' "$$" > "$ready" || exit 1
while :; do
    if IFS= read -rsn 1 -t .03 || read -t 0; then
        leave_reserve
    fi
    if { [[ -f $retire ]] || ! kill -0 "$EAGENT_FILE_OPENER_OWNER_PID" 2>/dev/null; } && [[ ! -f $handoff ]]; then
        pane=$("$HERDR_BIN_PATH" pane get "$HERDR_PANE_ID") || leave_reserve
        tab=$("$HERDR_BIN_PATH" tab get "$HERDR_TAB_ID") || leave_reserve
        if [[ $pane == *'"tab_id":"'"$HERDR_TAB_ID"'"'* && $tab == *'"label":"e editor reserve"'* && $tab == *'"pane_count":1,'* ]] && ! read -t 0; then
            rm -rf -- "$dir"
            exit 0
        fi
        leave_reserve
    fi
    if [[ -f $handoff ]]; then
        HERDR_TAB_ID=$(<"$handoff")
        export HERDR_TAB_ID
        if read -t 0; then leave_reserve; fi
        unset EAGENT_FILE_OPENER_OWNER_PID
        exec "$EAGENT_FILE_OPENER_BINARY" --internal-file-opener-pane
    fi
done
