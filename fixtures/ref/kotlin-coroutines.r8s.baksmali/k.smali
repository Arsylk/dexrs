.class public final Lk;
.super Lo0;
.source "r8-map-id-bd124a52170b8373e333c5ede22920dece4d8c45310e9dccf9d167b4d923498f"

# interfaces
.implements Lc0;


# instance fields
.field public b:I

.field public c:I

.field public d:B

.field public synthetic e:Lt0;


# virtual methods
.method public final d(Ljava/lang/Object;La;)Ljava/lang/Object;
    .registers 3

    .line 1
    check-cast p1, Lt0;

    .line 2
    .line 3
    invoke-virtual {p0, p1, p2}, Lk;->g(Ljava/lang/Object;Lc;)Lc;

    .line 4
    .line 5
    .line 6
    move-result-object p0

    .line 7
    check-cast p0, Lk;

    .line 8
    .line 9
    sget-object p1, La1;->a:La1;

    .line 10
    .line 11
    invoke-virtual {p0, p1}, Lk;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 12
    .line 13
    .line 14
    sget-object p0, Le;->a:Le;

    .line 15
    .line 16
    return-object p0
.end method

.method public final g(Ljava/lang/Object;Lc;)Lc;
    .registers 3

    .line 1
    new-instance p0, Lk;

    .line 2
    .line 3
    invoke-direct {p0, p2}, Ln0;-><init>(Lc;)V

    .line 4
    .line 5
    .line 6
    check-cast p1, Lt0;

    .line 7
    .line 8
    iput-object p1, p0, Lk;->e:Lt0;

    .line 9
    .line 10
    return-object p0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 7

    .line 1
    iget-object v0, p0, Lk;->e:Lt0;

    .line 2
    .line 3
    iget-byte v1, p0, Lk;->d:B

    .line 4
    .line 5
    const/4 v2, 0x1

    .line 6
    sget-object v3, Le;->a:Le;

    .line 7
    .line 8
    if-eqz v1, :cond_2

    .line 9
    .line 10
    const/4 v4, 0x2

    .line 11
    if-eq v1, v2, :cond_1

    .line 12
    .line 13
    if-ne v1, v4, :cond_0

    .line 14
    .line 15
    iget v1, p0, Lk;->c:I

    .line 16
    .line 17
    iget v2, p0, Lk;->b:I

    .line 18
    .line 19
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 20
    .line 21
    .line 22
    add-int/2addr v2, v1

    .line 23
    goto :goto_0

    .line 24
    :cond_0
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 25
    .line 26
    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 27
    .line 28
    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 29
    .line 30
    .line 31
    throw p0

    .line 32
    :cond_1
    iget v2, p0, Lk;->c:I

    .line 33
    .line 34
    iget v1, p0, Lk;->b:I

    .line 35
    .line 36
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 37
    .line 38
    .line 39
    :goto_0
    new-instance p1, Ljava/lang/Integer;

    .line 40
    .line 41
    invoke-direct {p1, v2}, Ljava/lang/Integer;-><init>(I)V

    .line 42
    .line 43
    .line 44
    iput-object v0, p0, Lk;->e:Lt0;

    .line 45
    .line 46
    iput v1, p0, Lk;->b:I

    .line 47
    .line 48
    iput v2, p0, Lk;->c:I

    .line 49
    .line 50
    iput-byte v4, p0, Lk;->d:B

    .line 51
    .line 52
    invoke-virtual {v0, p1, p0}, Lt0;->d(Ljava/lang/Integer;Lo0;)V

    .line 53
    .line 54
    .line 55
    return-object v3

    .line 56
    :cond_2
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 57
    .line 58
    .line 59
    new-instance p1, Ljava/lang/Integer;

    .line 60
    .line 61
    const/4 v1, 0x0

    .line 62
    invoke-direct {p1, v1}, Ljava/lang/Integer;-><init>(I)V

    .line 63
    .line 64
    .line 65
    iput-object v0, p0, Lk;->e:Lt0;

    .line 66
    .line 67
    iput v1, p0, Lk;->b:I

    .line 68
    .line 69
    iput v2, p0, Lk;->c:I

    .line 70
    .line 71
    iput-byte v2, p0, Lk;->d:B

    .line 72
    .line 73
    invoke-virtual {v0, p1, p0}, Lt0;->d(Ljava/lang/Integer;Lo0;)V

    .line 74
    .line 75
    .line 76
    return-object v3
.end method
