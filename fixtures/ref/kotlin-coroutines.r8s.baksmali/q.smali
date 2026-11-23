.class public final Lq;
.super Lx0;
.source "r8-map-id-bd124a52170b8373e333c5ede22920dece4d8c45310e9dccf9d167b4d923498f"

# interfaces
.implements Lc0;


# instance fields
.field public e:I

.field public f:Z

.field public synthetic g:I


# virtual methods
.method public final d(Ljava/lang/Object;La;)Ljava/lang/Object;
    .registers 3

    .line 1
    check-cast p1, Ljava/lang/Number;

    .line 2
    .line 3
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 4
    .line 5
    .line 6
    move-result p1

    .line 7
    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 8
    .line 9
    .line 10
    move-result-object p1

    .line 11
    invoke-virtual {p0, p1, p2}, Lq;->g(Ljava/lang/Object;Lc;)Lc;

    .line 12
    .line 13
    .line 14
    move-result-object p0

    .line 15
    check-cast p0, Lq;

    .line 16
    .line 17
    sget-object p1, La1;->a:La1;

    .line 18
    .line 19
    invoke-virtual {p0, p1}, Lq;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 20
    .line 21
    .line 22
    move-result-object p0

    .line 23
    return-object p0
.end method

.method public final g(Ljava/lang/Object;Lc;)Lc;
    .registers 4

    .line 1
    new-instance p0, Lq;

    .line 2
    .line 3
    const/4 v0, 0x2

    .line 4
    invoke-direct {p0, v0, p2}, Lx0;-><init>(ILc;)V

    .line 5
    .line 6
    .line 7
    check-cast p1, Ljava/lang/Number;

    .line 8
    .line 9
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 10
    .line 11
    .line 12
    move-result p1

    .line 13
    iput p1, p0, Lq;->g:I

    .line 14
    .line 15
    return-object p0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    iget v0, p0, Lq;->g:I

    .line 2
    .line 3
    iget-boolean v1, p0, Lq;->f:Z

    .line 4
    .line 5
    const/4 v2, 0x1

    .line 6
    if-eqz v1, :cond_1

    .line 7
    .line 8
    if-ne v1, v2, :cond_0

    .line 9
    .line 10
    iget v0, p0, Lq;->e:I

    .line 11
    .line 12
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 13
    .line 14
    .line 15
    goto :goto_0

    .line 16
    :cond_0
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 17
    .line 18
    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 19
    .line 20
    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 21
    .line 22
    .line 23
    throw p0

    .line 24
    :cond_1
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 25
    .line 26
    .line 27
    iput v0, p0, Lq;->g:I

    .line 28
    .line 29
    iput v0, p0, Lq;->e:I

    .line 30
    .line 31
    iput-boolean v2, p0, Lq;->f:Z

    .line 32
    .line 33
    invoke-static {p0}, Lfx/kotlin/coroutines/CoroutinesKt;->await(Lc;)Ljava/lang/Object;

    .line 34
    .line 35
    .line 36
    move-result-object p1

    .line 37
    sget-object p0, Le;->a:Le;

    .line 38
    .line 39
    if-ne p1, p0, :cond_2

    .line 40
    .line 41
    return-object p0

    .line 42
    :cond_2
    :goto_0
    check-cast p1, Ljava/lang/Number;

    .line 43
    .line 44
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 45
    .line 46
    .line 47
    move-result p0

    .line 48
    add-int/2addr p0, v0

    .line 49
    new-instance p1, Ljava/lang/Integer;

    .line 50
    .line 51
    invoke-direct {p1, p0}, Ljava/lang/Integer;-><init>(I)V

    .line 52
    .line 53
    .line 54
    return-object p1
.end method
