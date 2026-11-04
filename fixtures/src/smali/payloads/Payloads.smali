# Switch and array payloads in every shape: negative first key, mixed-sign sparse keys,
# every fill-array-data element width with odd element counts, and payloads sitting
# between instructions rather than at the end of the method.
.class public Lfx/smali/payloads/Payloads;
.super Ljava/lang/Object;
.source "Payloads.smali"

# packed-switch whose first key is negative, with a fallthrough to the next instruction
.method public static packedNegative(I)I
    .registers 2
    packed-switch p0, :table
    const/4 v0, 0x0
    return v0
    :m3
    const/4 v0, 0x1
    return v0
    :m2
    const/4 v0, 0x2
    return v0
    :zero
    const/4 v0, 0x3
    return v0
    :one
    const/4 v0, 0x4
    return v0
    :table
    .packed-switch -0x3
        :m3
        :m2
        :zero
        :zero
        :one
    .end packed-switch
.end method

# packed-switch with a single entry
.method public static packedSingle(I)I
    .registers 2
    packed-switch p0, :table
    const/4 v0, 0x0
    return v0
    :only
    const/4 v0, 0x1
    return v0
    :table
    .packed-switch 0x7fffffff
        :only
    .end packed-switch
.end method

# sparse-switch whose keys are sorted but span the whole int range
.method public static sparseMixed(I)I
    .registers 2
    sparse-switch p0, :table
    const/4 v0, 0x0
    return v0
    :min
    const/4 v0, 0x1
    return v0
    :neg
    const/4 v0, 0x2
    return v0
    :zero
    const/4 v0, 0x3
    return v0
    :big
    const/4 v0, 0x4
    return v0
    :max
    const/4 v0, 0x5
    return v0
    :table
    .sparse-switch
        -0x80000000 -> :min
        -0x64 -> :neg
        0x0 -> :zero
        0x5 -> :zero
        0x3e8 -> :big
        0x7fffffff -> :max
    .end sparse-switch
.end method

# empty sparse-switch: zero entries
.method public static sparseEmpty(I)I
    .registers 2
    sparse-switch p0, :table
    const/4 v0, 0x0
    return v0
    :table
    .sparse-switch
    .end sparse-switch
.end method

# fill-array-data with element widths 1, 2, 4 and 8 and odd element counts, so that
# payload sizes are odd and the assembler must insert alignment nops
.method public static fills()V
    .registers 8
    const/4 v0, 0x3
    new-array v1, v0, [B
    fill-array-data v1, :bytes
    const/4 v0, 0x5
    new-array v2, v0, [Z
    fill-array-data v2, :booleans
    const/4 v0, 0x3
    new-array v3, v0, [S
    fill-array-data v3, :shorts
    new-array v4, v0, [C
    fill-array-data v4, :chars
    new-array v5, v0, [I
    fill-array-data v5, :ints
    new-array v6, v0, [F
    fill-array-data v6, :floats
    new-array v7, v0, [J
    fill-array-data v7, :longs
    new-array v7, v0, [D
    fill-array-data v7, :doubles
    const/4 v0, 0x1
    new-array v1, v0, [B
    fill-array-data v1, :single
    const/4 v0, 0x0
    new-array v1, v0, [B
    fill-array-data v1, :empty
    return-void
    :bytes
    .array-data 1
        0x1t -0x2t 0x7ft
    .end array-data
    :booleans
    .array-data 1
        0x1t 0x0t 0x1t 0x1t 0x0t
    .end array-data
    :shorts
    .array-data 2
        0x1s -0x2s 0x7fffs
    .end array-data
    :chars
    .array-data 2
        0x61s 0x1234s 0xffffs
    .end array-data
    :ints
    .array-data 4
        0x1 -0x2 0x7fffffff
    .end array-data
    :floats
    .array-data 4
        1.5f -2.25f 0x7fc00000
    .end array-data
    :longs
    .array-data 8
        0x1L -0x2L 0x7fffffffffffffffL
    .end array-data
    :doubles
    .array-data 8
        1.5 -2.25 0x7ff8000000000000L
    .end array-data
    :single
    .array-data 1
        0x2at
    .end array-data
    :empty
    .array-data 4
    .end array-data
.end method

# payloads placed between instructions: the code jumps over them
.method public static interleaved(I)I
    .registers 3
    const/4 v0, 0x2
    new-array v1, v0, [I
    fill-array-data v1, :early_table
    goto :after_table
    :early_table
    .array-data 4
        0xa 0xb
    .end array-data
    :after_table
    packed-switch p0, :early_switch
    goto :after_switch
    :early_switch
    .packed-switch 0x1
        :case_one
        :case_two
    .end packed-switch
    :after_switch
    const/4 v0, 0x0
    return v0
    :case_one
    sparse-switch p0, :middle_sparse
    :case_two
    const/4 v0, 0x1
    return v0
    :middle_sparse
    .sparse-switch
        0x1 -> :case_two
    .end sparse-switch
    :tail
    const/4 v0, 0x2
    return v0
.end method

# a wide fill-array-data of 8-byte elements that is long enough for the payload size
# field to exceed one byte
.method public static wideTable()[J
    .registers 2
    const/16 v0, 0x41
    new-array v1, v0, [J
    fill-array-data v1, :table
    return-object v1
    :table
    .array-data 8
        0x0L 0x1L 0x2L 0x3L 0x4L 0x5L 0x6L 0x7L 0x8L 0x9L 0xaL 0xbL 0xcL 0xdL 0xeL 0xfL
        0x10L 0x11L 0x12L 0x13L 0x14L 0x15L 0x16L 0x17L 0x18L 0x19L 0x1aL 0x1bL 0x1cL 0x1dL 0x1eL 0x1fL
        0x20L 0x21L 0x22L 0x23L 0x24L 0x25L 0x26L 0x27L 0x28L 0x29L 0x2aL 0x2bL 0x2cL 0x2dL 0x2eL 0x2fL
        0x30L 0x31L 0x32L 0x33L 0x34L 0x35L 0x36L 0x37L 0x38L 0x39L 0x3aL 0x3bL 0x3cL 0x3dL 0x3eL 0x3fL
        0x40L
    .end array-data
.end method
