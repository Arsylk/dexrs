.class public final Lq4;
.super Ljava/lang/Object;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Lj4;


# instance fields
.field public final synthetic b:Lg5;

.field public final synthetic c:Lg7;


# direct methods
.method public constructor <init>(Lg5;Lg7;)V
    .registers 3

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lq4;->b:Lg5;

    .line 5
    .line 6
    iput-object p2, p0, Lq4;->c:Lg7;

    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final a(Ljava/lang/Object;Lf1;)Ljava/lang/Object;
    .registers 7

    .line 1
    instance-of v0, p2, Lp4;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p2

    .line 6
    check-cast v0, Lp4;

    .line 7
    .line 8
    iget v1, v0, Lp4;->g:I

    .line 9
    .line 10
    const/high16 v2, -0x80000000

    .line 11
    .line 12
    and-int v3, v1, v2

    .line 13
    .line 14
    if-eqz v3, :cond_0

    .line 15
    .line 16
    sub-int/2addr v1, v2

    .line 17
    iput v1, v0, Lp4;->g:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    new-instance v0, Lp4;

    .line 21
    .line 22
    invoke-direct {v0, p0, p2}, Lp4;-><init>(Lq4;Lf1;)V

    .line 23
    .line 24
    .line 25
    :goto_0
    iget-object p2, v0, Lp4;->f:Ljava/lang/Object;

    .line 26
    .line 27
    iget v1, v0, Lp4;->g:I

    .line 28
    .line 29
    const/4 v2, 0x1

    .line 30
    if-eqz v1, :cond_2

    .line 31
    .line 32
    if-ne v1, v2, :cond_1

    .line 33
    .line 34
    iget-object p1, v0, Lp4;->i:Ljava/lang/Object;

    .line 35
    .line 36
    iget-object p0, v0, Lp4;->e:Lq4;

    .line 37
    .line 38
    invoke-static {p2}, Lw5;->o(Ljava/lang/Object;)V

    .line 39
    .line 40
    .line 41
    goto :goto_1

    .line 42
    :cond_1
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 43
    .line 44
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 45
    .line 46
    .line 47
    const/4 p0, 0x0

    .line 48
    return-object p0

    .line 49
    :cond_2
    invoke-static {p2}, Lw5;->o(Ljava/lang/Object;)V

    .line 50
    .line 51
    .line 52
    iput-object p0, v0, Lp4;->e:Lq4;

    .line 53
    .line 54
    iput-object p1, v0, Lp4;->i:Ljava/lang/Object;

    .line 55
    .line 56
    iput v2, v0, Lp4;->g:I

    .line 57
    .line 58
    iget-object p2, p0, Lq4;->b:Lg5;

    .line 59
    .line 60
    invoke-interface {p2, p1, v0}, Lg5;->c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 61
    .line 62
    .line 63
    move-result-object p2

    .line 64
    sget-object v0, Lx1;->b:Lx1;

    .line 65
    .line 66
    if-ne p2, v0, :cond_3

    .line 67
    .line 68
    return-object v0

    .line 69
    :cond_3
    :goto_1
    check-cast p2, Ljava/lang/Boolean;

    .line 70
    .line 71
    invoke-virtual {p2}, Ljava/lang/Boolean;->booleanValue()Z

    .line 72
    .line 73
    .line 74
    move-result p2

    .line 75
    if-nez p2, :cond_4

    .line 76
    .line 77
    sget-object p0, Lc9;->a:Lc9;

    .line 78
    .line 79
    return-object p0

    .line 80
    :cond_4
    iget-object p2, p0, Lq4;->c:Lg7;

    .line 81
    .line 82
    iput-object p1, p2, Lg7;->b:Ljava/lang/Object;

    .line 83
    .line 84
    new-instance p1, La;

    .line 85
    .line 86
    invoke-direct {p1, p0}, La;-><init>(Ljava/lang/Object;)V

    .line 87
    .line 88
    .line 89
    throw p1
.end method
