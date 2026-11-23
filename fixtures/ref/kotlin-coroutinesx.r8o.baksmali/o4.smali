.class public final Lo4;
.super Ljava/lang/Object;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lj4;


# instance fields
.field public final synthetic b:Lf7;

.field public final synthetic c:Lj4;

.field public final synthetic d:Ljava/lang/Object;


# direct methods
.method public constructor <init>(Lf7;Lj4;Ljava/lang/Object;)V
    .registers 4

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lo4;->b:Lf7;

    .line 5
    .line 6
    iput-object p2, p0, Lo4;->c:Lj4;

    .line 7
    .line 8
    iput-object p3, p0, Lo4;->d:Ljava/lang/Object;

    .line 9
    .line 10
    return-void
.end method


# virtual methods
.method public final a(Ljava/lang/Object;Lf1;)Ljava/lang/Object;
    .registers 10

    .line 1
    instance-of v0, p2, Ln4;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p2

    .line 6
    check-cast v0, Ln4;

    .line 7
    .line 8
    iget v1, v0, Ln4;->g:I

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
    iput v1, v0, Ln4;->g:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    new-instance v0, Ln4;

    .line 21
    .line 22
    invoke-direct {v0, p0, p2}, Ln4;-><init>(Lo4;Lf1;)V

    .line 23
    .line 24
    .line 25
    :goto_0
    iget-object p2, v0, Ln4;->e:Ljava/lang/Object;

    .line 26
    .line 27
    iget v1, v0, Ln4;->g:I

    .line 28
    .line 29
    sget-object v2, Lc9;->a:Lc9;

    .line 30
    .line 31
    const/4 v3, 0x2

    .line 32
    const/4 v4, 0x1

    .line 33
    if-eqz v1, :cond_2

    .line 34
    .line 35
    if-eq v1, v4, :cond_1

    .line 36
    .line 37
    if-eq v1, v3, :cond_1

    .line 38
    .line 39
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 40
    .line 41
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 42
    .line 43
    .line 44
    const/4 p0, 0x0

    .line 45
    return-object p0

    .line 46
    :cond_1
    invoke-static {p2}, Lw5;->o(Ljava/lang/Object;)V

    .line 47
    .line 48
    .line 49
    return-object v2

    .line 50
    :cond_2
    invoke-static {p2}, Lw5;->o(Ljava/lang/Object;)V

    .line 51
    .line 52
    .line 53
    iget-object p2, p0, Lo4;->b:Lf7;

    .line 54
    .line 55
    iget v1, p2, Lf7;->b:I

    .line 56
    .line 57
    add-int/2addr v1, v4

    .line 58
    iput v1, p2, Lf7;->b:I

    .line 59
    .line 60
    sget-object p2, Lx1;->b:Lx1;

    .line 61
    .line 62
    const/4 v5, 0x3

    .line 63
    iget-object v6, p0, Lo4;->c:Lj4;

    .line 64
    .line 65
    if-ge v1, v5, :cond_4

    .line 66
    .line 67
    iput v4, v0, Ln4;->g:I

    .line 68
    .line 69
    invoke-interface {v6, p1, v0}, Lj4;->a(Ljava/lang/Object;Lf1;)Ljava/lang/Object;

    .line 70
    .line 71
    .line 72
    move-result-object p0

    .line 73
    if-ne p0, p2, :cond_3

    .line 74
    .line 75
    return-object p2

    .line 76
    :cond_3
    return-object v2

    .line 77
    :cond_4
    iput v3, v0, Ln4;->g:I

    .line 78
    .line 79
    iget-object p0, p0, Lo4;->d:Ljava/lang/Object;

    .line 80
    .line 81
    invoke-static {v6, p1, p0, v0}, Ly7;->c(Lj4;Ljava/lang/Object;Ljava/lang/Object;Lf1;)V

    .line 82
    .line 83
    .line 84
    return-object p2
.end method
