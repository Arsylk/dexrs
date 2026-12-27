# Dup: a constructor that stores a field before super() on one path and after it on the
# other, over a superclass whose constructor calls an overridable method: there is no one
# constructor call to put first, nor one a Java 25 flexible body could have, and no pass can
# move the stores, so it fails verify at the expression tier and again at the statement
# tier, and lists `verify` once. The rounds after the first rebuild it alone: `label`, which
# the string-concatenation pass rewrote in the first round, keeps that form.
.class public Lt/Dup;
.super Lt/DupBase;

.field private final x:I

.method public constructor <init>(I)V
    .registers 3
    invoke-static {p1}, Lt/Dup;->twice(I)I
    move-result v0
    if-eqz p1, :after
    iput v0, p0, Lt/Dup;->x:I
    invoke-direct {p0}, Lt/DupBase;-><init>()V
    goto :end
    :after
    invoke-direct {p0}, Lt/DupBase;-><init>()V
    iput v0, p0, Lt/Dup;->x:I
    :end
    invoke-virtual {p0}, Lt/Dup;->init()V
    return-void
.end method

.method public static twice(I)I
    .registers 2
    add-int v0, p0, p0
    return v0
.end method

.method public init()V
    .registers 1
    return-void
.end method

.method public static label(I)Ljava/lang/String;
    .registers 3
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "n="
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
