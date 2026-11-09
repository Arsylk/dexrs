.class public final Lr8/OkMaker;
.super Ljava/lang/Object;

# Creates Ok$P from another unit (hink r7.o): `ok.new P(true, i, j)`.

.method public static make(Lr8/Ok;II)Ljava/lang/Runnable;
    .registers 5
    new-instance v0, Lr8/Ok$P;
    const/4 v1, 0x1
    invoke-direct {v0, p0, v1, p1, p2}, Lr8/Ok$P;-><init>(Lr8/Ok;ZII)V
    return-object v0
.end method
