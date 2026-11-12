.class public Lt/Rc;
.super Ljava/lang/Object;

.field private k:I

.method public constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Lt/Rc;->k:I
    return-void
.end method

.method public dec(Ljava/lang/String;)Ljava/lang/String;
    .registers 7
    invoke-virtual {p1}, Ljava/lang/String;->toCharArray()[C
    move-result-object v0
    const/4 v1, 0
    :loop
    array-length v2, v0
    if-ge v1, v2, :done
    aget-char v3, v0, v1
    iget v4, p0, Lt/Rc;->k:I
    xor-int/2addr v3, v4
    int-to-char v3, v3
    aput-char v3, v0, v1
    add-int/lit8 v1, v1, 1
    goto :loop
    :done
    new-instance v5, Ljava/lang/String;
    invoke-direct {v5, v0}, Ljava/lang/String;-><init>([C)V
    return-object v5
.end method
