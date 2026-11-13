.class public Ls/S;
.super Ljava/lang/Object;

# invoke-interface of a program interface on a String: ART throws
# IncompatibleClassChangeError (String implements no program interface).
.method public static len()I
    .registers 1
    const-string v0, "abc"
    invoke-interface {v0}, Ls/I;->length()I
    move-result v0
    return v0
.end method

# The same through CharSequence, which String implements: folds.
.method public static seqLen()I
    .registers 1
    const-string v0, "abc"
    invoke-interface {v0}, Ljava/lang/CharSequence;->length()I
    move-result v0
    return v0
.end method

# A program interface on a helper object (BigInteger).
.method public static big()I
    .registers 2
    const-wide/16 v0, 5
    invoke-static {v0, v1}, Ljava/math/BigInteger;->valueOf(J)Ljava/math/BigInteger;
    move-result-object v0
    invoke-interface {v0}, Ls/I;->toByteArray()[B
    move-result-object v0
    array-length v0, v0
    return v0
.end method

# The same through the class itself: asks the helper.
.method public static bigOwn()I
    .registers 2
    const-wide/16 v0, 5
    invoke-static {v0, v1}, Ljava/math/BigInteger;->valueOf(J)Ljava/math/BigInteger;
    move-result-object v0
    invoke-virtual {v0}, Ljava/math/BigInteger;->toByteArray()[B
    move-result-object v0
    array-length v0, v0
    return v0
.end method
