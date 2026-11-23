.class public final La0;
.super Ljava/lang/Object;
.source "r8-map-id-3a9608421780c6214a00d293461f042fc8e04e74ab211a8b734684faa6908310"


# instance fields
.field public final a:B


# direct methods
.method public constructor <init>(I)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-byte p1, p0, La0;->a:B

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final a(Ld;)Ljava/lang/Object;
    .registers 7

    .line 1
    instance-of v0, p1, Lx;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p1

    .line 6
    check-cast v0, Lx;

    .line 7
    .line 8
    iget v1, v0, Lx;->g:I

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
    iput v1, v0, Lx;->g:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    new-instance v0, Lx;

    .line 21
    .line 22
    invoke-direct {v0, p0, p1}, Lx;-><init>(La0;Ld;)V

    .line 23
    .line 24
    .line 25
    :goto_0
    iget-object p1, v0, Lx;->e:Ljava/lang/Object;

    .line 26
    .line 27
    iget v1, v0, Lx;->g:I

    .line 28
    .line 29
    const/4 v2, 0x2

    .line 30
    const/4 v3, 0x1

    .line 31
    sget-object v4, Le;->a:Le;

    .line 32
    .line 33
    if-eqz v1, :cond_3

    .line 34
    .line 35
    if-eq v1, v3, :cond_2

    .line 36
    .line 37
    if-ne v1, v2, :cond_1

    .line 38
    .line 39
    iget p0, v0, Lx;->d:I

    .line 40
    .line 41
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 42
    .line 43
    .line 44
    goto :goto_2

    .line 45
    :cond_1
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 46
    .line 47
    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 48
    .line 49
    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 50
    .line 51
    .line 52
    throw p0

    .line 53
    :cond_2
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 54
    .line 55
    .line 56
    goto :goto_1

    .line 57
    :cond_3
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 58
    .line 59
    .line 60
    iput v3, v0, Lx;->g:I

    .line 61
    .line 62
    invoke-virtual {p0, v3, v0}, La0;->c(ILd;)Ljava/lang/Object;

    .line 63
    .line 64
    .line 65
    move-result-object p1

    .line 66
    if-eq p1, v4, :cond_4

    .line 67
    .line 68
    :goto_1
    check-cast p1, Ljava/lang/Number;

    .line 69
    .line 70
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 71
    .line 72
    .line 73
    move-result p0

    .line 74
    iput p0, v0, Lx;->d:I

    .line 75
    .line 76
    iput v2, v0, Lx;->g:I

    .line 77
    .line 78
    invoke-static {v0}, Lfx/kotlin/coroutines/CoroutinesKt;->intrinsic(Lc;)Ljava/lang/Object;

    .line 79
    .line 80
    .line 81
    move-result-object p1

    .line 82
    if-ne p1, v4, :cond_5

    .line 83
    .line 84
    :cond_4
    return-object v4

    .line 85
    :cond_5
    :goto_2
    check-cast p1, Ljava/lang/Number;

    .line 86
    .line 87
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 88
    .line 89
    .line 90
    move-result p1

    .line 91
    add-int/2addr p1, p0

    .line 92
    new-instance p0, Ljava/lang/Integer;

    .line 93
    .line 94
    invoke-direct {p0, p1}, Ljava/lang/Integer;-><init>(I)V

    .line 95
    .line 96
    .line 97
    return-object p0
.end method

.method public final b(Ld;)Ljava/lang/Object;
    .registers 6

    .line 1
    instance-of v0, p1, Ly;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p1

    .line 6
    check-cast v0, Ly;

    .line 7
    .line 8
    iget v1, v0, Ly;->g:I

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
    iput v1, v0, Ly;->g:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    new-instance v0, Ly;

    .line 21
    .line 22
    invoke-direct {v0, p0, p1}, Ly;-><init>(La0;Ld;)V

    .line 23
    .line 24
    .line 25
    :goto_0
    iget-object p1, v0, Ly;->e:Ljava/lang/Object;

    .line 26
    .line 27
    iget v1, v0, Ly;->g:I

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
    iget-byte p0, v0, Ly;->d:B

    .line 35
    .line 36
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 37
    .line 38
    .line 39
    goto :goto_1

    .line 40
    :cond_1
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 41
    .line 42
    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 43
    .line 44
    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 45
    .line 46
    .line 47
    throw p0

    .line 48
    :cond_2
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 49
    .line 50
    .line 51
    iget-byte p0, p0, La0;->a:B

    .line 52
    .line 53
    iput-byte p0, v0, Ly;->d:B

    .line 54
    .line 55
    iput v2, v0, Ly;->g:I

    .line 56
    .line 57
    invoke-static {v0}, Lfx/kotlin/coroutines/CoroutinesKt;->await(Lc;)Ljava/lang/Object;

    .line 58
    .line 59
    .line 60
    move-result-object p1

    .line 61
    sget-object v0, Le;->a:Le;

    .line 62
    .line 63
    if-ne p1, v0, :cond_3

    .line 64
    .line 65
    return-object v0

    .line 66
    :cond_3
    :goto_1
    check-cast p1, Ljava/lang/Number;

    .line 67
    .line 68
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 69
    .line 70
    .line 71
    move-result p1

    .line 72
    add-int/2addr p1, p0

    .line 73
    new-instance p0, Ljava/lang/Integer;

    .line 74
    .line 75
    invoke-direct {p0, p1}, Ljava/lang/Integer;-><init>(I)V

    .line 76
    .line 77
    .line 78
    return-object p0
.end method

.method public final c(ILd;)Ljava/lang/Object;
    .registers 7

    .line 1
    instance-of v0, p2, Lz;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p2

    .line 6
    check-cast v0, Lz;

    .line 7
    .line 8
    iget v1, v0, Lz;->g:I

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
    iput v1, v0, Lz;->g:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    new-instance v0, Lz;

    .line 21
    .line 22
    invoke-direct {v0, p0, p2}, Lz;-><init>(La0;Ld;)V

    .line 23
    .line 24
    .line 25
    :goto_0
    iget-object p2, v0, Lz;->e:Ljava/lang/Object;

    .line 26
    .line 27
    iget v1, v0, Lz;->g:I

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
    iget-boolean p1, v0, Lz;->d:Z

    .line 35
    .line 36
    invoke-static {p2}, Lw0;->c(Ljava/lang/Object;)V

    .line 37
    .line 38
    .line 39
    goto :goto_1

    .line 40
    :cond_1
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 41
    .line 42
    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 43
    .line 44
    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 45
    .line 46
    .line 47
    throw p0

    .line 48
    :cond_2
    invoke-static {p2}, Lw0;->c(Ljava/lang/Object;)V

    .line 49
    .line 50
    .line 51
    iput-boolean p1, v0, Lz;->d:Z

    .line 52
    .line 53
    iput v2, v0, Lz;->g:I

    .line 54
    .line 55
    invoke-virtual {p0, v0}, La0;->b(Ld;)Ljava/lang/Object;

    .line 56
    .line 57
    .line 58
    move-result-object p2

    .line 59
    sget-object p0, Le;->a:Le;

    .line 60
    .line 61
    if-ne p2, p0, :cond_3

    .line 62
    .line 63
    return-object p0

    .line 64
    :cond_3
    :goto_1
    check-cast p2, Ljava/lang/Number;

    .line 65
    .line 66
    invoke-virtual {p2}, Ljava/lang/Number;->intValue()I

    .line 67
    .line 68
    .line 69
    move-result p0

    .line 70
    add-int/2addr p0, p1

    .line 71
    new-instance p1, Ljava/lang/Integer;

    .line 72
    .line 73
    invoke-direct {p1, p0}, Ljava/lang/Integer;-><init>(I)V

    .line 74
    .line 75
    .line 76
    return-object p1
.end method
