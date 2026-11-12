.class public Lbl/SubA;
.super Lbl/SupA;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Lbl/SupA;-><init>()V
    return-void
.end method

.method public greet(I)Ljava/lang/String;
    .registers 3
    const-string v0, "B"
    return-object v0
.end method

.method public bump()V
    .registers 2
    iget v0, p0, Lbl/SupA;->count:I
    add-int/lit8 v0, v0, 0x64
    iput v0, p0, Lbl/SupA;->count:I
    return-void
.end method

.method public risky(Ljava/lang/String;)Ljava/lang/String;
    .registers 3
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation
    const-string v0, "sub"
    return-object v0
.end method

# R8 staticized these: an invoke-super through a parameter of a static method.
.method public static callGreet(Lbl/SubA;I)Ljava/lang/String;
    .registers 3
    invoke-super {p0, p1}, Lbl/SupA;->greet(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static callBump(Lbl/SubA;)I
    .registers 2
    invoke-super {p0}, Lbl/SupA;->bump()V
    invoke-super {p0}, Lbl/SupA;->bump()V
    iget v0, p0, Lbl/SupA;->count:I
    return v0
.end method

.method public static callRisky(Lbl/SubA;Ljava/lang/String;)Ljava/lang/String;
    .registers 3
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation
    invoke-super {p0, p1}, Lbl/SupA;->risky(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
