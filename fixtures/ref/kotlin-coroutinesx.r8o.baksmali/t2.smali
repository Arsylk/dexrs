.class public final Lt2;
.super Ln8;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lg5;


# instance fields
.field public e:I

.field public f:B

.field public synthetic g:Ljava/lang/Object;

.field public final synthetic h:I


# direct methods
.method public constructor <init>(ILf1;)V
    .registers 3

    .line 1
    iput p1, p0, Lt2;->h:I

    .line 2
    .line 3
    invoke-direct {p0, p2}, Lg1;-><init>(Lf1;)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    check-cast p1, Lj4;

    .line 2
    .line 3
    check-cast p2, Lf1;

    .line 4
    .line 5
    invoke-virtual {p0, p2, p1}, Lt2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    check-cast p0, Lt2;

    .line 10
    .line 11
    sget-object p1, Lc9;->a:Lc9;

    .line 12
    .line 13
    invoke-virtual {p0, p1}, Lt2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    return-object p0
.end method

.method public final e(Lf1;Ljava/lang/Object;)Lf1;
    .registers 4

    .line 1
    new-instance v0, Lt2;

    .line 2
    .line 3
    iget p0, p0, Lt2;->h:I

    .line 4
    .line 5
    invoke-direct {v0, p0, p1}, Lt2;-><init>(ILf1;)V

    .line 6
    .line 7
    .line 8
    iput-object p2, v0, Lt2;->g:Ljava/lang/Object;

    .line 9
    .line 10
    return-object v0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 10

    .line 1
    iget-object v0, p0, Lt2;->g:Ljava/lang/Object;

    .line 2
    .line 3
    check-cast v0, Lj4;

    .line 4
    .line 5
    iget-byte v1, p0, Lt2;->f:B

    .line 6
    .line 7
    iget v2, p0, Lt2;->h:I

    .line 8
    .line 9
    const/4 v3, 0x2

    .line 10
    const/4 v4, 0x1

    .line 11
    sget-object v5, Lx1;->b:Lx1;

    .line 12
    .line 13
    if-eqz v1, :cond_2

    .line 14
    .line 15
    if-eq v1, v4, :cond_1

    .line 16
    .line 17
    if-ne v1, v3, :cond_0

    .line 18
    .line 19
    iget v1, p0, Lt2;->e:I

    .line 20
    .line 21
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 22
    .line 23
    .line 24
    goto :goto_2

    .line 25
    :cond_0
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 26
    .line 27
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 28
    .line 29
    .line 30
    const/4 p0, 0x0

    .line 31
    return-object p0

    .line 32
    :cond_1
    iget v1, p0, Lt2;->e:I

    .line 33
    .line 34
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 35
    .line 36
    .line 37
    goto :goto_1

    .line 38
    :cond_2
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 39
    .line 40
    .line 41
    if-gt v4, v2, :cond_5

    .line 42
    .line 43
    move p1, v4

    .line 44
    :goto_0
    new-instance v1, Ljava/lang/Integer;

    .line 45
    .line 46
    invoke-direct {v1, p1}, Ljava/lang/Integer;-><init>(I)V

    .line 47
    .line 48
    .line 49
    iput-object v0, p0, Lt2;->g:Ljava/lang/Object;

    .line 50
    .line 51
    iput p1, p0, Lt2;->e:I

    .line 52
    .line 53
    iput-byte v4, p0, Lt2;->f:B

    .line 54
    .line 55
    invoke-interface {v0, v1, p0}, Lj4;->a(Ljava/lang/Object;Lf1;)Ljava/lang/Object;

    .line 56
    .line 57
    .line 58
    move-result-object v1

    .line 59
    if-eq v1, v5, :cond_3

    .line 60
    .line 61
    move v1, p1

    .line 62
    :goto_1
    rem-int/lit8 p1, v1, 0x2

    .line 63
    .line 64
    if-nez p1, :cond_4

    .line 65
    .line 66
    iput-object v0, p0, Lt2;->g:Ljava/lang/Object;

    .line 67
    .line 68
    iput v1, p0, Lt2;->e:I

    .line 69
    .line 70
    iput-byte v3, p0, Lt2;->f:B

    .line 71
    .line 72
    const-wide/16 v6, 0x1

    .line 73
    .line 74
    invoke-static {v6, v7, p0}, Ly8;->b(JLg1;)Ljava/lang/Object;

    .line 75
    .line 76
    .line 77
    move-result-object p1

    .line 78
    if-ne p1, v5, :cond_4

    .line 79
    .line 80
    :cond_3
    return-object v5

    .line 81
    :cond_4
    :goto_2
    if-eq v1, v2, :cond_5

    .line 82
    .line 83
    add-int/lit8 p1, v1, 0x1

    .line 84
    .line 85
    goto :goto_0

    .line 86
    :cond_5
    sget-object p0, Lc9;->a:Lc9;

    .line 87
    .line 88
    return-object p0
.end method
