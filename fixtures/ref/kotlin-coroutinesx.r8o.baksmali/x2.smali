.class public final Lx2;
.super Ln8;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lg5;


# instance fields
.field public synthetic e:Ljava/lang/Object;


# virtual methods
.method public final c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    check-cast p1, Lw1;

    .line 2
    .line 3
    check-cast p2, Lf1;

    .line 4
    .line 5
    invoke-virtual {p0, p2, p1}, Lx2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    check-cast p0, Lx2;

    .line 10
    .line 11
    sget-object p1, Lc9;->a:Lc9;

    .line 12
    .line 13
    invoke-virtual {p0, p1}, Lx2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    return-object p0
.end method

.method public final e(Lf1;Ljava/lang/Object;)Lf1;
    .registers 3

    .line 1
    new-instance p0, Lx2;

    .line 2
    .line 3
    invoke-direct {p0, p1}, Lg1;-><init>(Lf1;)V

    .line 4
    .line 5
    .line 6
    iput-object p2, p0, Lx2;->e:Ljava/lang/Object;

    .line 7
    .line 8
    return-object p0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    .line 1
    iget-object p0, p0, Lx2;->e:Ljava/lang/Object;

    .line 2
    .line 3
    check-cast p0, Lw1;

    .line 4
    .line 5
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 6
    .line 7
    .line 8
    invoke-interface {p0}, Lw1;->i()Ll1;

    .line 9
    .line 10
    .line 11
    move-result-object p0

    .line 12
    sget-object p1, Ls1;->d:Lh1;

    .line 13
    .line 14
    invoke-interface {p0, p1}, Ll1;->b(Lk1;)Lj1;

    .line 15
    .line 16
    .line 17
    move-result-object p0

    .line 18
    check-cast p0, Ls1;

    .line 19
    .line 20
    if-eqz p0, :cond_0

    .line 21
    .line 22
    iget-object p0, p0, Ls1;->c:Ljava/lang/String;

    .line 23
    .line 24
    return-object p0

    .line 25
    :cond_0
    const/4 p0, 0x0

    .line 26
    return-object p0
.end method
