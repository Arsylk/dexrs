.class public final Ls/S;
.super Ljava/lang/Object;
.source "S.java"

# Static fields the tests give values by hand-built facts.
.field static TABLE:[I
.field static NAME:Ljava/lang/String;
.field static COUNT:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# A pure helper of this class.
.method static twice(I)I
    .registers 2
    add-int v0, p0, p0
    return v0
.end method

# A helper that stores into a static: never removable, never folded.
.method static bump(I)I
    .registers 2
    sput p0, Ls/S;->COUNT:I
    return p0
.end method

# Arithmetic over constants, with a debug local bound to the result.
.method public static arith()I
    .registers 3
    .line 1
    const/4 v0, 3
    mul-int/lit8 v1, v0, 7
    .local v1, "b":I
    add-int/lit8 v1, v1, 1
    return v1
.end method

# A pure helper call of this class: folds and leaves.
.method public static helper()I
    .registers 2
    const/16 v0, 21
    invoke-static {v0}, Ls/S;->twice(I)I
    move-result v1
    return v1
.end method

# A pure helper of another class: folds; removable only when that class is init-pure.
.method public static otherHelper()I
    .registers 2
    const/4 v0, 5
    invoke-static {v0}, Ls/T;->pure(I)I
    move-result v1
    return v1
.end method

# A storing helper: kept as it is.
.method public static storing()I
    .registers 2
    const/4 v0, 4
    invoke-static {v0}, Ls/S;->bump(I)I
    move-result v1
    return v1
.end method

# An opaque branch: the condition is a constant.
.method public static branch(I)I
    .registers 4
    const/4 v0, 2
    mul-int/lit8 v1, v0, 3
    const/4 v2, 6
    if-ne v1, v2, :other
    add-int/lit8 p0, p0, 1
    :join
    return p0
    :other
    add-int/lit8 p0, p0, 2
    goto :join
.end method

# A pure call in a try range: removed with the catch edge and the handler.
.method public static guarded()I
    .registers 3
    :try_start
    const/16 v0, 10
    invoke-static {v0}, Ls/S;->twice(I)I
    move-result v1
    :try_end
    .catch Ljava/lang/RuntimeException; {:try_start .. :try_end} :handler
    return v1
    :handler
    move-exception v2
    const/4 v1, -1
    return v1
.end method

# A phi of two equal computed constants at the start of a try block: not folded there (a phi
# of plain constants is never folded at all, docs/DEOBF.md §6.2).
.method public static phiInTry(I)I
    .registers 5
    if-eqz p0, :b
    const/16 v0, 90
    mul-int/lit8 v0, v0, 2
    goto :join
    :b
    const/16 v0, 60
    mul-int/lit8 v0, v0, 3
    :join
    :try_start
    invoke-static {p0}, Ls/S;->twice(I)I
    move-result v1
    :try_end
    .catch Ljava/lang/RuntimeException; {:try_start .. :try_end} :handler
    add-int v2, v1, v0
    return v2
    :handler
    move-exception v3
    return v0
.end method

# A folded string compared by reference: the fold is refused (identity).
.method public static identity(Ljava/lang/String;)Z
    .registers 4
    const/16 v0, 104
    invoke-static {v0}, Ljava/lang/String;->valueOf(C)Ljava/lang/String;
    move-result-object v1
    if-ne v1, p0, :no
    const/4 v2, 1
    return v2
    :no
    const/4 v2, 0
    return v2
.end method

# A static table element.
.method public static table()I
    .registers 3
    sget-object v0, Ls/S;->TABLE:[I
    const/4 v1, 2
    aget v2, v0, v1
    return v2
.end method

# A static string.
.method public static name()Ljava/lang/String;
    .registers 1
    sget-object v0, Ls/S;->NAME:Ljava/lang/String;
    return-object v0
.end method

# A builder whose observer folds: the builder goes.
.method public static builder()Ljava/lang/String;
    .registers 3
    new-instance v0, Ljava/lang/StringBuilder;
    const-string v1, "a"
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V
    const-string v2, "b"
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v1
    return-object v1
.end method

# A modelled framework object the method builds: replayed.
.method public static random()I
    .registers 4
    new-instance v0, Ljava/util/Random;
    const-wide/16 v1, 42
    invoke-direct {v0, v1, v2}, Ljava/util/Random;-><init>(J)V
    const/16 v1, 1000
    invoke-virtual {v0, v1}, Ljava/util/Random;->nextInt(I)I
    move-result v3
    return v3
.end method

# `new String(char[])` over a local array.
.method public static chars()Ljava/lang/String;
    .registers 4
    const/4 v0, 2
    new-array v1, v0, [C
    fill-array-data v1, :data
    new-instance v2, Ljava/lang/String;
    invoke-direct {v2, v1}, Ljava/lang/String;-><init>([C)V
    return-object v2
    :data
    .array-data 2
        0x68s
        0x69s
    .end array-data
.end method

# A discarded pure call: removed.
.method public static discarded()V
    .registers 1
    const/4 v0, 7
    invoke-static {v0}, Ls/S;->twice(I)I
    return-void
.end method

# A non-printable name that only a reflective lookup reads: a decoy, kept.
.method public static decoy()Ljava/lang/Class;
    .registers 2
    const/4 v0, 1
    invoke-static {v0}, Ljava/lang/String;->valueOf(C)Ljava/lang/String;
    move-result-object v1
    invoke-static {v1}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v0
    return-object v0
.end method

# An instance String field read.
.method public field(Ls/T;)Ljava/lang/String;
    .registers 3
    iget-object v0, p1, Ls/T;->tag:Ljava/lang/String;
    return-object v0
.end method

# What is computed from a plain value folds (docs/DEOBF.md §6.2): the length of the instance
# field's string.
.method public fieldLength(Ls/T;)I
    .registers 4
    iget-object v0, p1, Ls/T;->tag:Ljava/lang/String;
    invoke-virtual {v0}, Ljava/lang/String;->length()I
    move-result v1
    return v1
.end method

# The length of the static string, and the static scalar plus one: computed from plain
# values, they fold; the reads alone do not.
.method public static nameLength()I
    .registers 2
    sget-object v0, Ls/S;->NAME:Ljava/lang/String;
    invoke-virtual {v0}, Ljava/lang/String;->length()I
    move-result v1
    return v1
.end method

.method public static countPlusOne()I
    .registers 1
    sget v0, Ls/S;->COUNT:I
    add-int/lit8 v0, v0, 1
    return v0
.end method

# A phi of two reads of the same static: plain, never a replacement.
.method public static countPhi(I)I
    .registers 2
    if-eqz p0, :b
    sget v0, Ls/S;->COUNT:I
    goto :join
    :b
    sget v0, Ls/S;->COUNT:I
    :join
    return v0
.end method

# Reads of the static scalar from a method the initialisation runs.
.method public static count()I
    .registers 1
    sget v0, Ls/S;->COUNT:I
    return v0
.end method

# Whether the argument is the static table itself.
.method static isTable([I)I
    .registers 3
    sget-object v0, Ls/S;->TABLE:[I
    if-ne p0, v0, :no
    const/4 v1, 1
    return v1
    :no
    const/4 v1, 0
    return v1
.end method

# Passes the static table to a helper that compares it by reference.
.method public static tableArg()I
    .registers 2
    sget-object v0, Ls/S;->TABLE:[I
    invoke-static {v0}, Ls/S;->isTable([I)I
    move-result v1
    return v1
.end method

# A counter a call keeps (its store stays, so does the call).
.field static HITS:I

.method static touch()V
    .registers 1
    sget v0, Ls/S;->HITS:I
    add-int/lit8 v0, v0, 1
    sput v0, Ls/S;->HITS:I
    return-void
.end method

# A phi of two equal computed constants in a handler entry that covers no code and shares its start
# with the join it falls through to: not folded there (the constant would cover code at a
# start another block has, `verify` invariant 7).
.method public static phiInHandler(I)I
    .registers 2
    const/4 v0, 2
    add-int/lit8 v0, v0, 3
    :t1
    invoke-static {}, Ls/S;->touch()V
    :e1
    .catchall {:t1 .. :e1} :join
    const/4 v0, 4
    add-int/lit8 v0, v0, 1
    :t2
    invoke-static {}, Ls/S;->touch()V
    :e2
    .catchall {:t2 .. :e2} :join
    const/4 v0, 7
    :join
    add-int/2addr v0, p0
    return v0
.end method

# A stateful decoder: advances its state array in place and returns the new state.
.method static next([I)I
    .registers 3
    const/4 v0, 0
    aget v1, p0, v0
    mul-int/lit8 v1, v1, 31
    add-int/lit8 v1, v1, 7
    aput v1, p0, v0
    return v1
.end method

# The decoder called in a loop over a state built before it: each call sees the previous
# one's state, so nothing folds (sum(3) is 37965, not 3 * 38).
.method public static stateLoop(I)I
    .registers 6
    const/4 v0, 1
    new-array v1, v0, [I
    const/4 v2, 0
    aput v0, v1, v2
    const/4 v3, 0
    const/4 v4, 0
    :loop
    if-ge v4, p0, :done
    invoke-static {v1}, Ls/S;->next([I)I
    move-result v0
    add-int/2addr v3, v0
    add-int/lit8 v4, v4, 1
    goto :loop
    :done
    return v3
.end method

# A read-only JDK member in a loop over a state built before it: its earlier calls change
# nothing, so it folds (Arrays.hashCode(new int[]{1}) is 32).
.method public static hashLoop(I)I
    .registers 6
    const/4 v0, 1
    new-array v1, v0, [I
    const/4 v2, 0
    aput v0, v1, v2
    const/4 v3, 0
    const/4 v4, 0
    :loop
    if-ge v4, p0, :done
    invoke-static {v1}, Ljava/util/Arrays;->hashCode([I)I
    move-result v0
    add-int/2addr v3, v0
    add-int/lit8 v4, v4, 1
    goto :loop
    :done
    return v3
.end method

# A table read in a loop over a local array built before it: reads keep the contents known.
.method public static readLoop(I)I
    .registers 6
    const/4 v0, 3
    new-array v1, v0, [I
    const/4 v2, 0
    const/16 v0, 11
    aput v0, v1, v2
    const/4 v3, 0
    const/4 v4, 0
    :loop
    if-ge v4, p0, :done
    aget v0, v1, v2
    add-int/2addr v3, v0
    add-int/lit8 v4, v4, 1
    goto :loop
    :done
    return v3
.end method

# A seeded Random drawn in a do-while loop, the last draw read back through an array: the
# replay would run the draw once (loopRandomBox gives 70 for n = 5, not the first draw).
.method public static drawLoop(I)I
    .registers 6
    new-instance v0, Ljava/util/Random;
    const-wide/16 v1, 42
    invoke-direct {v0, v1, v2}, Ljava/util/Random;-><init>(J)V
    const/4 v1, 0
    :loop
    const/16 v2, 100
    invoke-virtual {v0, v2}, Ljava/util/Random;->nextInt(I)I
    move-result v3
    add-int/lit8 v1, v1, 1
    if-lt v1, p0, :loop
    const/4 v2, 1
    new-array v4, v2, [I
    const/4 v2, 0
    aput v3, v4, v2
    aget v3, v4, v2
    return v3
.end method

# A rejection loop (`while (true)`, d8 --release's shape) over a seeded Random.
.method public static rejectLoop()I
    .registers 6
    new-instance v0, Ljava/util/Random;
    const-wide/16 v1, 7
    invoke-direct {v0, v1, v2}, Ljava/util/Random;-><init>(J)V
    :loop
    const/16 v2, 1000
    invoke-virtual {v0, v2}, Ljava/util/Random;->nextInt(I)I
    move-result v3
    const/16 v4, 900
    if-le v3, v4, :loop
    const/4 v2, 1
    new-array v4, v2, [I
    const/4 v2, 0
    aput v3, v4, v2
    aget v3, v4, v2
    return v3
.end method

# A builder observer that throws (charAt past the end) and whose result is discarded: the
# builder stays, so the exception does.
.method public static builderThrows()Ljava/lang/String;
    .registers 3
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "ab"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const/4 v1, 5
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->charAt(I)C
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v2
    return-object v2
.end method

# A discarded length(), which cannot throw: the builder goes.
.method public static builderLength()Ljava/lang/String;
    .registers 3
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "ab"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->length()I
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v2
    return-object v2
.end method

# A helper declared to return Object.
.method static obj()Ljava/lang/Object;
    .registers 1
    const-string v0, "hello"
    return-object v0
.end method

# Its call, cast to String (§6.2, fold-object-invokes).
.method public static objectCall()Ljava/lang/String;
    .registers 1
    invoke-static {}, Ls/S;->obj()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, Ljava/lang/String;
    return-object v0
.end method

# A constant switch key that no case matches: the default edge.
.method public static switchDefault()I
    .registers 2
    const/4 v0, 3
    packed-switch v0, :table
    const/16 v1, 9
    return v1
    :c1
    const/4 v1, 1
    return v1
    :c2
    const/4 v1, 2
    return v1
    :table
    .packed-switch 0x1
        :c1
        :c2
    .end packed-switch
.end method

# Two unused reads of a framework static: both removals rest on the framework assumption.
.method public static charsets()I
    .registers 2
    sget-object v0, Ljava/nio/charset/StandardCharsets;->UTF_8:Ljava/nio/charset/Charset;
    sget-object v1, Ljava/nio/charset/StandardCharsets;->UTF_8:Ljava/nio/charset/Charset;
    const/4 v0, 1
    return v0
.end method

# The first read stays: the second's removal rests on it, not on the assumption.
.method public static charsetKept()Ljava/nio/charset/Charset;
    .registers 2
    sget-object v0, Ljava/nio/charset/StandardCharsets;->UTF_8:Ljava/nio/charset/Charset;
    sget-object v1, Ljava/nio/charset/StandardCharsets;->UTF_8:Ljava/nio/charset/Charset;
    return-object v0
.end method
