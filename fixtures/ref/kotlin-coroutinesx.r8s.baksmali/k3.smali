.class public final Lk3;
.super Lm3;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Ly1;
.implements Lf1;


# static fields
.field public static final synthetic h:J


# instance fields
.field private volatile synthetic _reusableCancellableContinuation$volatile:Ljava/lang/Object;

.field public final d:Lo1;

.field public final e:Lg1;

.field public f:Ljava/lang/Object;

.field public final g:Ljava/lang/Object;


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    const-class v1, Lk3;

    .line 4
    .line 5
    const-string v2, "_reusableCancellableContinuation$volatile"

    .line 6
    .line 7
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 8
    .line 9
    .line 10
    move-result-object v1

    .line 11
    invoke-virtual {v0, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 12
    .line 13
    .line 14
    move-result-wide v0

    .line 15
    sput-wide v0, Lk3;->h:J

    .line 16
    .line 17
    return-void
.end method

.method public constructor <init>(Lo1;Lg1;)V
    .registers 4

    .line 1
    const/4 v0, -0x1

    .line 2
    invoke-direct {p0, v0}, Lm3;-><init>(I)V

    .line 3
    .line 4
    .line 5
    iput-object p1, p0, Lk3;->d:Lo1;

    .line 6
    .line 7
    iput-object p2, p0, Lk3;->e:Lg1;

    .line 8
    .line 9
    sget-object p1, Lc3;->b:Lp2;

    .line 10
    .line 11
    iput-object p1, p0, Lk3;->f:Ljava/lang/Object;

    .line 12
    .line 13
    invoke-interface {p2}, Lf1;->g()Ll1;

    .line 14
    .line 15
    .line 16
    move-result-object p1

    .line 17
    const/4 p2, 0x0

    .line 18
    invoke-static {p2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 19
    .line 20
    .line 21
    move-result-object p2

    .line 22
    sget-object v0, Ly8;->j:Lw0;

    .line 23
    .line 24
    invoke-interface {p1, p2, v0}, Ll1;->l(Ljava/lang/Object;Lg5;)Ljava/lang/Object;

    .line 25
    .line 26
    .line 27
    move-result-object p1

    .line 28
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 29
    .line 30
    .line 31
    iput-object p1, p0, Lk3;->g:Ljava/lang/Object;

    .line 32
    .line 33
    return-void
.end method


# virtual methods
.method public final c()Lf1;
    .registers 1

    .line 1
    return-object p0
.end method

.method public final f()Ly1;
    .registers 1

    .line 1
    iget-object p0, p0, Lk3;->e:Lg1;

    .line 2
    .line 3
    return-object p0
.end method

.method public final g()Ll1;
    .registers 1

    .line 1
    iget-object p0, p0, Lk3;->e:Lg1;

    .line 2
    .line 3
    invoke-interface {p0}, Lf1;->g()Ll1;

    .line 4
    .line 5
    .line 6
    move-result-object p0

    .line 7
    return-object p0
.end method

.method public final i()Ljava/lang/Object;
    .registers 3

    .line 1
    iget-object v0, p0, Lk3;->f:Ljava/lang/Object;

    .line 2
    .line 3
    sget-boolean v1, La3;->a:Z

    .line 4
    .line 5
    sget-object v1, Lc3;->b:Lp2;

    .line 6
    .line 7
    iput-object v1, p0, Lk3;->f:Ljava/lang/Object;

    .line 8
    .line 9
    return-object v0
.end method

.method public final j(Ljava/lang/Object;)V
    .registers 10

    .line 1
    invoke-static {p1}, Lm7;->a(Ljava/lang/Object;)Ljava/lang/Throwable;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    const/4 v1, 0x0

    .line 6
    if-nez v0, :cond_0

    .line 7
    .line 8
    move-object v2, p1

    .line 9
    goto :goto_0

    .line 10
    :cond_0
    new-instance v2, La1;

    .line 11
    .line 12
    invoke-direct {v2, v0, v1}, La1;-><init>(Ljava/lang/Throwable;Z)V

    .line 13
    .line 14
    .line 15
    :goto_0
    iget-object v0, p0, Lk3;->d:Lo1;

    .line 16
    .line 17
    iget-object v3, p0, Lk3;->e:Lg1;

    .line 18
    .line 19
    invoke-interface {v3}, Lf1;->g()Ll1;

    .line 20
    .line 21
    .line 22
    move-result-object v4

    .line 23
    :try_start_0
    invoke-virtual {v0}, Lo1;->j()Z

    .line 24
    .line 25
    .line 26
    move-result v4
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_4

    .line 27
    if-eqz v4, :cond_1

    .line 28
    .line 29
    iput-object v2, p0, Lk3;->f:Ljava/lang/Object;

    .line 30
    .line 31
    iput v1, p0, Lm3;->c:I

    .line 32
    .line 33
    invoke-interface {v3}, Lf1;->g()Ll1;

    .line 34
    .line 35
    .line 36
    move-result-object p1

    .line 37
    :try_start_1
    invoke-virtual {v0, p1, p0}, Lo1;->h(Ll1;Lm3;)V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 38
    .line 39
    .line 40
    return-void

    .line 41
    :catchall_0
    move-exception p0

    .line 42
    new-instance v1, Lj3;

    .line 43
    .line 44
    invoke-direct {v1, p0, v0, p1}, Lj3;-><init>(Ljava/lang/Throwable;Lo1;Ll1;)V

    .line 45
    .line 46
    .line 47
    throw v1

    .line 48
    :cond_1
    sget-boolean v0, La3;->a:Z

    .line 49
    .line 50
    invoke-static {}, Ls8;->a()Lx3;

    .line 51
    .line 52
    .line 53
    move-result-object v0

    .line 54
    iget-wide v4, v0, Lx3;->d:J

    .line 55
    .line 56
    const-wide v6, 0x100000000L

    .line 57
    .line 58
    .line 59
    .line 60
    .line 61
    cmp-long v4, v4, v6

    .line 62
    .line 63
    if-ltz v4, :cond_2

    .line 64
    .line 65
    iput-object v2, p0, Lk3;->f:Ljava/lang/Object;

    .line 66
    .line 67
    iput v1, p0, Lm3;->c:I

    .line 68
    .line 69
    invoke-virtual {v0, p0}, Lx3;->p(Lm3;)V

    .line 70
    .line 71
    .line 72
    return-void

    .line 73
    :cond_2
    const/4 v1, 0x1

    .line 74
    invoke-virtual {v0, v1}, Lx3;->q(Z)V

    .line 75
    .line 76
    .line 77
    :try_start_2
    invoke-interface {v3}, Lf1;->g()Ll1;

    .line 78
    .line 79
    .line 80
    move-result-object v2

    .line 81
    iget-object v4, p0, Lk3;->g:Ljava/lang/Object;

    .line 82
    .line 83
    invoke-static {v2, v4}, Ly8;->o(Ll1;Ljava/lang/Object;)Ljava/lang/Object;

    .line 84
    .line 85
    .line 86
    move-result-object v4
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_2

    .line 87
    :try_start_3
    invoke-virtual {v3, p1}, Lm;->j(Ljava/lang/Object;)V
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_1

    .line 88
    .line 89
    .line 90
    :try_start_4
    invoke-static {v2, v4}, Ly8;->j(Ll1;Ljava/lang/Object;)V

    .line 91
    .line 92
    .line 93
    :cond_3
    invoke-virtual {v0}, Lx3;->s()Z

    .line 94
    .line 95
    .line 96
    move-result p1

    .line 97
    if-nez p1, :cond_3

    .line 98
    .line 99
    goto :goto_1

    .line 100
    :catchall_1
    move-exception p1

    .line 101
    invoke-static {v2, v4}, Ly8;->j(Ll1;Ljava/lang/Object;)V

    .line 102
    .line 103
    .line 104
    throw p1
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_2

    .line 105
    :catchall_2
    move-exception p1

    .line 106
    :try_start_5
    invoke-virtual {p0, p1}, Lm3;->h(Ljava/lang/Throwable;)V
    :try_end_5
    .catchall {:try_start_5 .. :try_end_5} :catchall_3

    .line 107
    .line 108
    .line 109
    :goto_1
    invoke-virtual {v0, v1}, Lx3;->o(Z)V

    .line 110
    .line 111
    .line 112
    return-void

    .line 113
    :catchall_3
    move-exception p0

    .line 114
    invoke-virtual {v0, v1}, Lx3;->o(Z)V

    .line 115
    .line 116
    .line 117
    throw p0

    .line 118
    :catchall_4
    move-exception p0

    .line 119
    new-instance p1, Lj3;

    .line 120
    .line 121
    invoke-direct {p1, p0, v0, v4}, Lj3;-><init>(Ljava/lang/Throwable;Lo1;Ll1;)V

    .line 122
    .line 123
    .line 124
    throw p1
.end method

.method public final p()Ljava/lang/StackTraceElement;
    .registers 1

    .line 1
    const/4 p0, 0x0

    .line 2
    return-object p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    const-string v1, "DispatchedContinuation["

    .line 4
    .line 5
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    iget-object v1, p0, Lk3;->d:Lo1;

    .line 9
    .line 10
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 11
    .line 12
    .line 13
    const-string v1, ", "

    .line 14
    .line 15
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 16
    .line 17
    .line 18
    iget-object p0, p0, Lk3;->e:Lg1;

    .line 19
    .line 20
    invoke-static {p0}, Lc3;->i(Lf1;)Ljava/lang/String;

    .line 21
    .line 22
    .line 23
    move-result-object p0

    .line 24
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 25
    .line 26
    .line 27
    const/16 p0, 0x5d

    .line 28
    .line 29
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 30
    .line 31
    .line 32
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 33
    .line 34
    .line 35
    move-result-object p0

    .line 36
    return-object p0
.end method
