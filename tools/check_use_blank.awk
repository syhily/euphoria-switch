FNR == 1 {
    in_use = 0
    after_use = 0
    prev_line = 0
}
/^[[:space:]]*(pub([[:space:]]*\([^)]*\))?[[:space:]]+)?use([[:space:]]|;|$)/ {
    in_use = 1
    after_use = 0
}
in_use {
    code = $0
    sub(/\/\/.*$/, "", code)
    if (code ~ /;[[:space:]]*$/) {
        in_use = 0
        after_use = 1
        prev_blank = 0
    }
    next
}
after_use {
    if ($0 ~ /^[[:space:]]*$/) {
        prev_blank = 1
        after_use = 0
        next
    }
    line = $0
    sub(/^[[:space:]]+/, "", line)
    if (line ~ /^#\[/ || line ~ /^(pub([[:space:]]*\([^)]*\))?[[:space:]]+)?use([[:space:]]|;|$)/) {
        next
    }
    if (line !~ /^}/) {
        printf "%s:%d: expected a blank line after the use block\n", FILENAME, FNR
        bad = 1
    }
    after_use = 0
}
END {
    exit bad
}
