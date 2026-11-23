.class public final Lp;
.super Lx0;
.source "r8-map-id-3a9608421780c6214a00d293461f042fc8e04e74ab211a8b734684faa6908310"

# interfaces
.implements Lb0;


# instance fields
.field public e:I

.field public f:B


# virtual methods
.method public final e(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    .line 1
    check-cast p1, Lc;

    .line 2
    .line 3
    invoke-virtual {p0, p1}, Lp;->f(Lc;)Lc;

    .line 4
    .line 5
    .line 6
    move-result-object p0

    .line 7
    check-cast p0, Lp;

    .line 8
    .line 9
    sget-object p1, La1;->a:La1;

    .line 10
    .line 11
    invoke-virtual {p0, p1}, Lp;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 12
    .line 13
    .line 14
    move-result-object p0

    .line 15
    return-object p0
.end method

.method public final f(Lc;)Lc;
    .registers 3

    .line 1
    new-instance p0, Lp;

    .line 2
    .line 3
    const/4 v0, 0x1

    .line 4
    invoke-direct {p0, v0, p1}, Lx0;-><init>(ILc;)V

    .line 5
    .line 6
    .line 7
    return-object p0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 7

    .line 1
    iget-byte v0, p0, Lp;->f:B

    .line 2
    .line 3
    const/4 v1, 0x2

    .line 4
    const/4 v2, 0x1

    .line 5
    sget-object v3, Le;->a:Le;

    .line 6
    .line 7
    if-eqz v0, :cond_2

    .line 8
    .line 9
    if-eq v0, v2, :cond_1

    .line 10
    .line 11
    if-ne v0, v1, :cond_0

    .line 12
    .line 13
    iget p0, p0, Lp;->e:I

    .line 14
    .line 15
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 16
    .line 17
    .line 18
    goto :goto_1

    .line 19
    :cond_0
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 20
    .line 21
    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 22
    .line 23
    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 24
    .line 25
    .line 26
    throw p0

    .line 27
    :cond_1
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 28
    .line 29
    .line 30
    goto :goto_0

    .line 31
    :cond_2
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 32
    .line 33
    .line 34
    new-instance p1, La0;

    .line 35
    .line 36
    const/4 v0, 0x5

    .line 37
    invoke-direct {p1, v0}, La0;-><init>(I)V

    .line 38
    .line 39
    .line 40
    iput-byte v2, p0, Lp;->f:B

    .line 41
    .line 42
    invoke-virtual {p1, p0}, La0;->a(Ld;)Ljava/lang/Object;

    .line 43
    .line 44
    .line 45
    move-result-object p1

    .line 46
    if-eq p1, v3, :cond_3

    .line 47
    .line 48
    :goto_0
    check-cast p1, Ljava/lang/Number;

    .line 49
    .line 50
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 51
    .line 52
    .line 53
    move-result p1

    .line 54
    new-instance v0, La0;

    .line 55
    .line 56
    invoke-direct {v0, v2}, La0;-><init>(I)V

    .line 57
    .line 58
    .line 59
    iput p1, p0, Lp;->e:I

    .line 60
    .line 61
    iput-byte v1, p0, Lp;->f:B

    .line 62
    .line 63
    invoke-virtual {v0, p0}, La0;->b(Ld;)Ljava/lang/Object;

    .line 64
    .line 65
    .line 66
    move-result-object p0

    .line 67
    if-ne p0, v3, :cond_4

    .line 68
    .line 69
    :cond_3
    return-object v3

    .line 70
    :cond_4
    move v4, p1

    .line 71
    move-object p1, p0

    .line 72
    move p0, v4

    .line 73
    :goto_1
    check-cast p1, Ljava/lang/Number;

    .line 74
    .line 75
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 76
    .line 77
    .line 78
    move-result p1

    .line 79
    add-int/2addr p1, p0

    .line 80
    new-instance p0, Ljava/lang/Integer;

    .line 81
    .line 82
    invoke-direct {p0, p1}, Ljava/lang/Integer;-><init>(I)V

    .line 83
    .line 84
    .line 85
    return-object p0
.end method
