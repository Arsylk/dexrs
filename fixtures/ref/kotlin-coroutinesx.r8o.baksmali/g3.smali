.class public final Lg3;
.super Lc;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# virtual methods
.method public final W(Ln8;)Ljava/lang/Object;
    .registers 4

    .line 1
    :cond_0
    invoke-virtual {p0}, Lj6;->C()Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    instance-of v1, v0, Ls5;

    .line 6
    .line 7
    if-nez v1, :cond_3

    .line 8
    .line 9
    instance-of p0, v0, La1;

    .line 10
    .line 11
    if-eqz p0, :cond_2

    .line 12
    .line 13
    check-cast v0, La1;

    .line 14
    .line 15
    iget-object p0, v0, La1;->a:Ljava/lang/Throwable;

    .line 16
    .line 17
    sget-boolean v0, La3;->b:Z

    .line 18
    .line 19
    if-eqz v0, :cond_1

    .line 20
    .line 21
    invoke-static {p0, p1}, Lb8;->a(Ljava/lang/Throwable;Ly1;)Ljava/lang/Throwable;

    .line 22
    .line 23
    .line 24
    move-result-object p0

    .line 25
    throw p0

    .line 26
    :cond_1
    throw p0

    .line 27
    :cond_2
    invoke-static {v0}, Ly8;->n(Ljava/lang/Object;)Ljava/lang/Object;

    .line 28
    .line 29
    .line 30
    move-result-object p0

    .line 31
    goto :goto_0

    .line 32
    :cond_3
    invoke-virtual {p0, v0}, Lj6;->P(Ljava/lang/Object;)I

    .line 33
    .line 34
    .line 35
    move-result v0

    .line 36
    if-ltz v0, :cond_0

    .line 37
    .line 38
    new-instance v0, Lg6;

    .line 39
    .line 40
    invoke-static {p1}, Ly8;->g(Lf1;)Lf1;

    .line 41
    .line 42
    .line 43
    move-result-object p1

    .line 44
    invoke-direct {v0, p1, p0}, Lg6;-><init>(Lf1;Lg3;)V

    .line 45
    .line 46
    .line 47
    invoke-virtual {v0}, Lz;->t()V

    .line 48
    .line 49
    .line 50
    new-instance p1, Ln7;

    .line 51
    .line 52
    invoke-direct {p1, v0}, Ln7;-><init>(Lg6;)V

    .line 53
    .line 54
    .line 55
    const/4 v1, 0x1

    .line 56
    invoke-static {p0, v1, p1}, Ly7;->g(Lc6;ZLf6;)Lo3;

    .line 57
    .line 58
    .line 59
    move-result-object p0

    .line 60
    new-instance p1, Lp3;

    .line 61
    .line 62
    invoke-direct {p1, p0}, Lp3;-><init>(Lo3;)V

    .line 63
    .line 64
    .line 65
    invoke-virtual {v0, p1}, Lz;->v(La7;)V

    .line 66
    .line 67
    .line 68
    invoke-virtual {v0}, Lz;->s()Ljava/lang/Object;

    .line 69
    .line 70
    .line 71
    move-result-object p0

    .line 72
    :goto_0
    return-object p0
.end method
