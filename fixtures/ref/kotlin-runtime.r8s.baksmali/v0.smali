.class public final Lv0;
.super La1;
.source "r8-map-id-8c074b789b7d2bfb16a7197b0d1113ef9fd18f3f9cbf097ae645cffd76a73e8a"

# interfaces
.implements Lr;


# instance fields
.field public e:I

.field public f:Z

.field public synthetic g:Ljava/lang/String;


# virtual methods
.method public final c(Ljava/lang/Object;Lf;)Ljava/lang/Object;
    .registers 4

    .line 1
    check-cast p1, Ljava/lang/String;

    .line 2
    .line 3
    new-instance p0, Lv0;

    .line 4
    .line 5
    const/4 v0, 0x2

    .line 6
    invoke-direct {p0, v0, p2}, La1;-><init>(ILf;)V

    .line 7
    .line 8
    .line 9
    iput-object p1, p0, Lv0;->g:Ljava/lang/String;

    .line 10
    .line 11
    sget-object p1, Lh;->c:Lh;

    .line 12
    .line 13
    invoke-virtual {p0, p1}, Lv0;->g(Ljava/lang/Object;)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    return-object p0
.end method

.method public final g(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 6

    .line 1
    iget-object v0, p0, Lv0;->g:Ljava/lang/String;

    .line 2
    .line 3
    iget-boolean v1, p0, Lv0;->f:Z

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
    iget p0, p0, Lv0;->e:I

    .line 11
    .line 12
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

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
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 25
    .line 26
    .line 27
    invoke-virtual {v0}, Ljava/lang/String;->length()I

    .line 28
    .line 29
    .line 30
    move-result p1

    .line 31
    iput-object v0, p0, Lv0;->g:Ljava/lang/String;

    .line 32
    .line 33
    iput p1, p0, Lv0;->e:I

    .line 34
    .line 35
    iput-boolean v2, p0, Lv0;->f:Z

    .line 36
    .line 37
    invoke-static {p0}, Lfx/kotlin/runtime/RuntimeKt;->await(Lf;)Ljava/lang/Object;

    .line 38
    .line 39
    .line 40
    move-result-object p0

    .line 41
    sget-object v1, Lj;->a:Lj;

    .line 42
    .line 43
    if-ne p0, v1, :cond_2

    .line 44
    .line 45
    return-object v1

    .line 46
    :cond_2
    move v3, p1

    .line 47
    move-object p1, p0

    .line 48
    move p0, v3

    .line 49
    :goto_0
    new-instance v1, Ljava/lang/StringBuilder;

    .line 50
    .line 51
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    .line 52
    .line 53
    .line 54
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 55
    .line 56
    .line 57
    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 58
    .line 59
    .line 60
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 61
    .line 62
    .line 63
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 64
    .line 65
    .line 66
    move-result-object p0

    .line 67
    return-object p0
.end method
