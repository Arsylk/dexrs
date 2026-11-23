.class public final Lx0;
.super Ljava/lang/Object;
.source "r8-map-id-bece0357e7bcb30281d152cb18bba5c2dc9a499987735ca0838444cb7867db98"

# interfaces
.implements Ljava/io/Serializable;


# instance fields
.field public a:Lc;

.field public b:Ljava/lang/Object;


# virtual methods
.method public final toString()Ljava/lang/String;
    .registers 3

    .line 1
    iget-object v0, p0, Lx0;->b:Ljava/lang/Object;

    .line 2
    .line 3
    sget-object v1, Lw0;->a:Lw0;

    .line 4
    .line 5
    if-eq v0, v1, :cond_1

    .line 6
    .line 7
    if-ne v0, v1, :cond_0

    .line 8
    .line 9
    iget-object v0, p0, Lx0;->a:Lc;

    .line 10
    .line 11
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 12
    .line 13
    .line 14
    const/16 v0, 0x2a

    .line 15
    .line 16
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 17
    .line 18
    .line 19
    move-result-object v0

    .line 20
    iput-object v0, p0, Lx0;->b:Ljava/lang/Object;

    .line 21
    .line 22
    const/4 v1, 0x0

    .line 23
    iput-object v1, p0, Lx0;->a:Lc;

    .line 24
    .line 25
    :cond_0
    invoke-static {v0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    .line 26
    .line 27
    .line 28
    move-result-object p0

    .line 29
    return-object p0

    .line 30
    :cond_1
    const-string p0, "Lazy value not initialized yet."

    .line 31
    .line 32
    return-object p0
.end method
