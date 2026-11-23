.class public final Lu0;
.super La1;
.source "r8-map-id-8c074b789b7d2bfb16a7197b0d1113ef9fd18f3f9cbf097ae645cffd76a73e8a"

# interfaces
.implements Lr;


# instance fields
.field public e:Z

.field public synthetic f:I


# virtual methods
.method public final c(Ljava/lang/Object;Lf;)Ljava/lang/Object;
    .registers 4

    .line 1
    check-cast p1, Ljava/lang/Number;

    .line 2
    .line 3
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 4
    .line 5
    .line 6
    move-result p0

    .line 7
    new-instance p1, Lu0;

    .line 8
    .line 9
    const/4 v0, 0x2

    .line 10
    invoke-direct {p1, v0, p2}, La1;-><init>(ILf;)V

    .line 11
    .line 12
    .line 13
    iput p0, p1, Lu0;->f:I

    .line 14
    .line 15
    sget-object p0, Lh;->c:Lh;

    .line 16
    .line 17
    invoke-virtual {p1, p0}, Lu0;->g(Ljava/lang/Object;)Ljava/lang/Object;

    .line 18
    .line 19
    .line 20
    move-result-object p0

    .line 21
    return-object p0
.end method

.method public final g(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    iget v0, p0, Lu0;->f:I

    .line 2
    .line 3
    iget-boolean v1, p0, Lu0;->e:Z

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
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 11
    .line 12
    .line 13
    goto :goto_0

    .line 14
    :cond_0
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 15
    .line 16
    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 17
    .line 18
    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 19
    .line 20
    .line 21
    throw p0

    .line 22
    :cond_1
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 23
    .line 24
    .line 25
    iput v0, p0, Lu0;->f:I

    .line 26
    .line 27
    iput-boolean v2, p0, Lu0;->e:Z

    .line 28
    .line 29
    invoke-static {p0}, Lfx/kotlin/runtime/RuntimeKt;->await(Lf;)Ljava/lang/Object;

    .line 30
    .line 31
    .line 32
    move-result-object p1

    .line 33
    sget-object p0, Lj;->a:Lj;

    .line 34
    .line 35
    if-ne p1, p0, :cond_2

    .line 36
    .line 37
    return-object p0

    .line 38
    :cond_2
    :goto_0
    check-cast p1, Ljava/lang/Number;

    .line 39
    .line 40
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 41
    .line 42
    .line 43
    move-result p0

    .line 44
    mul-int/lit8 v0, v0, 0xa

    .line 45
    .line 46
    add-int/2addr v0, p0

    .line 47
    new-instance p0, Ljava/lang/Integer;

    .line 48
    .line 49
    invoke-direct {p0, v0}, Ljava/lang/Integer;-><init>(I)V

    .line 50
    .line 51
    .line 52
    return-object p0
.end method
