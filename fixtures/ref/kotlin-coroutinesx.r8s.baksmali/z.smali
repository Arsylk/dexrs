.class public Lz;
.super Lm3;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Ly1;
.implements Ld9;
.implements Lf1;


# static fields
.field public static final synthetic f:J

.field public static final synthetic g:J

.field public static final synthetic h:J


# instance fields
.field private volatile synthetic _decisionAndIndex$volatile:I

.field private volatile synthetic _parentHandle$volatile:Ljava/lang/Object;

.field private volatile synthetic _state$volatile:Ljava/lang/Object;

.field public final d:Lf1;

.field public final e:Ll1;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    const-class v1, Lz;

    .line 4
    .line 5
    const-string v2, "_decisionAndIndex$volatile"

    .line 6
    .line 7
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 8
    .line 9
    .line 10
    move-result-object v2

    .line 11
    invoke-virtual {v0, v2}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 12
    .line 13
    .line 14
    move-result-wide v2

    .line 15
    sput-wide v2, Lz;->f:J

    .line 16
    .line 17
    const-string v2, "_state$volatile"

    .line 18
    .line 19
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 20
    .line 21
    .line 22
    move-result-object v2

    .line 23
    invoke-virtual {v0, v2}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 24
    .line 25
    .line 26
    move-result-wide v2

    .line 27
    sput-wide v2, Lz;->h:J

    .line 28
    .line 29
    const-string v2, "_parentHandle$volatile"

    .line 30
    .line 31
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 32
    .line 33
    .line 34
    move-result-object v1

    .line 35
    invoke-virtual {v0, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 36
    .line 37
    .line 38
    move-result-wide v0

    .line 39
    sput-wide v0, Lz;->g:J

    .line 40
    .line 41
    return-void
.end method

.method public constructor <init>(ILf1;)V
    .registers 3

    .line 1
    invoke-direct {p0, p1}, Lm3;-><init>(I)V

    .line 2
    .line 3
    .line 4
    iput-object p2, p0, Lz;->d:Lf1;

    .line 5
    .line 6
    sget-boolean p1, La3;->a:Z

    .line 7
    .line 8
    invoke-interface {p2}, Lf1;->g()Ll1;

    .line 9
    .line 10
    .line 11
    move-result-object p1

    .line 12
    iput-object p1, p0, Lz;->e:Ll1;

    .line 13
    .line 14
    const p1, 0x1fffffff

    .line 15
    .line 16
    .line 17
    iput p1, p0, Lz;->_decisionAndIndex$volatile:I

    .line 18
    .line 19
    sget-object p1, Lf;->a:Lf;

    .line 20
    .line 21
    iput-object p1, p0, Lz;->_state$volatile:Ljava/lang/Object;

    .line 22
    .line 23
    return-void
.end method

.method public static B(La7;Ljava/lang/Object;ILq7;)Ljava/lang/Object;
    .registers 10

    .line 1
    instance-of v0, p1, La1;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    sget-boolean p0, La3;->a:Z

    .line 6
    .line 7
    return-object p1

    .line 8
    :cond_0
    const/4 v0, 0x1

    .line 9
    if-eq p2, v0, :cond_1

    .line 10
    .line 11
    const/4 v0, 0x2

    .line 12
    if-eq p2, v0, :cond_1

    .line 13
    .line 14
    return-object p1

    .line 15
    :cond_1
    if-nez p3, :cond_2

    .line 16
    .line 17
    instance-of p2, p0, Ly;

    .line 18
    .line 19
    if-nez p2, :cond_2

    .line 20
    .line 21
    return-object p1

    .line 22
    :cond_2
    new-instance v0, Ly0;

    .line 23
    .line 24
    instance-of p2, p0, Ly;

    .line 25
    .line 26
    if-eqz p2, :cond_3

    .line 27
    .line 28
    check-cast p0, Ly;

    .line 29
    .line 30
    :goto_0
    move-object v2, p0

    .line 31
    goto :goto_1

    .line 32
    :cond_3
    const/4 p0, 0x0

    .line 33
    goto :goto_0

    .line 34
    :goto_1
    const/4 v4, 0x0

    .line 35
    const/16 v5, 0x10

    .line 36
    .line 37
    move-object v1, p1

    .line 38
    move-object v3, p3

    .line 39
    invoke-direct/range {v0 .. v5}, Ly0;-><init>(Ljava/lang/Object;Ly;Lq7;Ljava/util/concurrent/CancellationException;I)V

    .line 40
    .line 41
    .line 42
    return-object v0
.end method

.method public static x(La7;Ljava/lang/Object;)V
    .registers 5

    .line 1
    new-instance v0, Ljava/lang/IllegalStateException;

    .line 2
    .line 3
    new-instance v1, Ljava/lang/StringBuilder;

    .line 4
    .line 5
    const-string v2, "It\'s prohibited to register multiple handlers, tried to register "

    .line 6
    .line 7
    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 8
    .line 9
    .line 10
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 11
    .line 12
    .line 13
    const-string p0, ", already has "

    .line 14
    .line 15
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 16
    .line 17
    .line 18
    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 19
    .line 20
    .line 21
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 22
    .line 23
    .line 24
    move-result-object p0

    .line 25
    invoke-virtual {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    .line 26
    .line 27
    .line 28
    move-result-object p0

    .line 29
    invoke-direct {v0, p0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 30
    .line 31
    .line 32
    throw v0
.end method


# virtual methods
.method public final A(Ljava/lang/Object;ILq7;)V
    .registers 13

    .line 1
    :goto_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Lz;->h:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object v7

    .line 9
    instance-of v3, v7, La7;

    .line 10
    .line 11
    if-eqz v3, :cond_3

    .line 12
    .line 13
    move-object v0, v7

    .line 14
    check-cast v0, La7;

    .line 15
    .line 16
    invoke-static {v0, p1, p2, p3}, Lz;->B(La7;Ljava/lang/Object;ILq7;)Ljava/lang/Object;

    .line 17
    .line 18
    .line 19
    move-result-object v8

    .line 20
    :goto_1
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 21
    .line 22
    sget-wide v5, Lz;->h:J

    .line 23
    .line 24
    move-object v4, p0

    .line 25
    invoke-virtual/range {v3 .. v8}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 26
    .line 27
    .line 28
    move-result p0

    .line 29
    move-object v6, v4

    .line 30
    if-eqz p0, :cond_1

    .line 31
    .line 32
    invoke-virtual {v6}, Lz;->w()Z

    .line 33
    .line 34
    .line 35
    move-result p0

    .line 36
    if-nez p0, :cond_0

    .line 37
    .line 38
    invoke-virtual {v6}, Lz;->o()V

    .line 39
    .line 40
    .line 41
    :cond_0
    invoke-virtual {v6, p2}, Lz;->q(I)V

    .line 42
    .line 43
    .line 44
    return-void

    .line 45
    :cond_1
    invoke-virtual {v3, v6, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 46
    .line 47
    .line 48
    move-result-object p0

    .line 49
    if-eq p0, v7, :cond_2

    .line 50
    .line 51
    move-object p0, v6

    .line 52
    goto :goto_0

    .line 53
    :cond_2
    move-object p0, v6

    .line 54
    goto :goto_1

    .line 55
    :cond_3
    move-object v6, p0

    .line 56
    instance-of p0, v7, La0;

    .line 57
    .line 58
    if-eqz p0, :cond_5

    .line 59
    .line 60
    move-object v1, v7

    .line 61
    check-cast v1, La0;

    .line 62
    .line 63
    const/4 v5, 0x1

    .line 64
    sget-wide v2, La0;->c:J

    .line 65
    .line 66
    const/4 v4, 0x0

    .line 67
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapInt(Ljava/lang/Object;JII)Z

    .line 68
    .line 69
    .line 70
    move-result p0

    .line 71
    if-eqz p0, :cond_5

    .line 72
    .line 73
    if-eqz p3, :cond_4

    .line 74
    .line 75
    iget-object p0, v1, La1;->a:Ljava/lang/Throwable;

    .line 76
    .line 77
    invoke-virtual {v6, p3, p0, p1}, Lz;->l(Lq7;Ljava/lang/Throwable;Ljava/lang/Object;)V

    .line 78
    .line 79
    .line 80
    :cond_4
    return-void

    .line 81
    :cond_5
    const-string p0, "Already resumed, but proposed with update "

    .line 82
    .line 83
    invoke-static {p0, p1}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 84
    .line 85
    .line 86
    return-void
.end method

.method public final C(Ljava/lang/Object;Lq7;)Lp2;
    .registers 13

    .line 1
    sget-object v0, Lc3;->a:Lp2;

    .line 2
    .line 3
    :goto_0
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 4
    .line 5
    sget-wide v2, Lz;->h:J

    .line 6
    .line 7
    invoke-virtual {v1, p0, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object v8

    .line 11
    instance-of v1, v8, La7;

    .line 12
    .line 13
    if-eqz v1, :cond_3

    .line 14
    .line 15
    move-object v1, v8

    .line 16
    check-cast v1, La7;

    .line 17
    .line 18
    iget v4, p0, Lm3;->c:I

    .line 19
    .line 20
    invoke-static {v1, p1, v4, p2}, Lz;->B(La7;Ljava/lang/Object;ILq7;)Ljava/lang/Object;

    .line 21
    .line 22
    .line 23
    move-result-object v9

    .line 24
    :goto_1
    sget-object v4, Li;->a:Lsun/misc/Unsafe;

    .line 25
    .line 26
    sget-wide v6, Lz;->h:J

    .line 27
    .line 28
    move-object v5, p0

    .line 29
    invoke-virtual/range {v4 .. v9}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 30
    .line 31
    .line 32
    move-result p0

    .line 33
    if-eqz p0, :cond_1

    .line 34
    .line 35
    invoke-virtual {v5}, Lz;->w()Z

    .line 36
    .line 37
    .line 38
    move-result p0

    .line 39
    if-nez p0, :cond_0

    .line 40
    .line 41
    invoke-virtual {v5}, Lz;->o()V

    .line 42
    .line 43
    .line 44
    :cond_0
    return-object v0

    .line 45
    :cond_1
    invoke-virtual {v4, v5, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 46
    .line 47
    .line 48
    move-result-object p0

    .line 49
    if-eq p0, v8, :cond_2

    .line 50
    .line 51
    move-object p0, v5

    .line 52
    goto :goto_0

    .line 53
    :cond_2
    move-object p0, v5

    .line 54
    goto :goto_1

    .line 55
    :cond_3
    const/4 p0, 0x0

    .line 56
    return-object p0
.end method

.method public final a(Lf0;I)V
    .registers 9

    .line 1
    :goto_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v2, Lz;->f:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v2, v3}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 6
    .line 7
    .line 8
    move-result v4

    .line 9
    const v1, 0x1fffffff

    .line 10
    .line 11
    .line 12
    and-int v5, v4, v1

    .line 13
    .line 14
    if-ne v5, v1, :cond_1

    .line 15
    .line 16
    shr-int/lit8 v1, v4, 0x1d

    .line 17
    .line 18
    shl-int/lit8 v1, v1, 0x1d

    .line 19
    .line 20
    add-int v5, v1, p2

    .line 21
    .line 22
    move-object v1, p0

    .line 23
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapInt(Ljava/lang/Object;JII)Z

    .line 24
    .line 25
    .line 26
    move-result p0

    .line 27
    if-eqz p0, :cond_0

    .line 28
    .line 29
    invoke-virtual {v1, p1}, Lz;->v(La7;)V

    .line 30
    .line 31
    .line 32
    return-void

    .line 33
    :cond_0
    move-object p0, v1

    .line 34
    goto :goto_0

    .line 35
    :cond_1
    const-string p0, "invokeOnCancellation should be called at most once"

    .line 36
    .line 37
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 38
    .line 39
    .line 40
    return-void
.end method

.method public final b(Ljava/util/concurrent/CancellationException;)V
    .registers 12

    .line 1
    :goto_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Lz;->h:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object v7

    .line 9
    instance-of v0, v7, La7;

    .line 10
    .line 11
    if-nez v0, :cond_8

    .line 12
    .line 13
    instance-of v0, v7, La1;

    .line 14
    .line 15
    if-nez v0, :cond_5

    .line 16
    .line 17
    instance-of v0, v7, Ly0;

    .line 18
    .line 19
    if-eqz v0, :cond_4

    .line 20
    .line 21
    move-object v0, v7

    .line 22
    check-cast v0, Ly0;

    .line 23
    .line 24
    iget-object v3, v0, Ly0;->e:Ljava/lang/Throwable;

    .line 25
    .line 26
    if-nez v3, :cond_3

    .line 27
    .line 28
    const/4 v3, 0x0

    .line 29
    const/16 v4, 0xf

    .line 30
    .line 31
    invoke-static {v0, v3, p1, v4}, Ly0;->a(Ly0;Ly;Ljava/util/concurrent/CancellationException;I)Ly0;

    .line 32
    .line 33
    .line 34
    move-result-object v8

    .line 35
    :goto_1
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 36
    .line 37
    sget-wide v5, Lz;->h:J

    .line 38
    .line 39
    move-object v4, p0

    .line 40
    invoke-virtual/range {v3 .. v8}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 41
    .line 42
    .line 43
    move-result p0

    .line 44
    move-object v9, v4

    .line 45
    if-eqz p0, :cond_1

    .line 46
    .line 47
    iget-object p0, v0, Ly0;->b:Ly;

    .line 48
    .line 49
    if-eqz p0, :cond_0

    .line 50
    .line 51
    invoke-virtual {v9, p0, p1}, Lz;->k(Ly;Ljava/lang/Throwable;)V

    .line 52
    .line 53
    .line 54
    :cond_0
    iget-object p0, v0, Ly0;->c:Lq7;

    .line 55
    .line 56
    if-eqz p0, :cond_5

    .line 57
    .line 58
    iget-object v0, v0, Ly0;->a:Ljava/lang/Object;

    .line 59
    .line 60
    invoke-virtual {v9, p0, p1, v0}, Lz;->l(Lq7;Ljava/lang/Throwable;Ljava/lang/Object;)V

    .line 61
    .line 62
    .line 63
    return-void

    .line 64
    :cond_1
    invoke-virtual {v3, v9, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 65
    .line 66
    .line 67
    move-result-object p0

    .line 68
    if-eq p0, v7, :cond_2

    .line 69
    .line 70
    move-object p0, p1

    .line 71
    move-object v4, v9

    .line 72
    goto :goto_3

    .line 73
    :cond_2
    move-object p0, v9

    .line 74
    goto :goto_1

    .line 75
    :cond_3
    const-string p0, "Must be called at most once"

    .line 76
    .line 77
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 78
    .line 79
    .line 80
    return-void

    .line 81
    :cond_4
    move-object v9, p0

    .line 82
    new-instance v3, Ly0;

    .line 83
    .line 84
    const/4 v6, 0x0

    .line 85
    const/16 v8, 0xe

    .line 86
    .line 87
    const/4 v5, 0x0

    .line 88
    move-object v4, v7

    .line 89
    move-object v7, p1

    .line 90
    invoke-direct/range {v3 .. v8}, Ly0;-><init>(Ljava/lang/Object;Ly;Lq7;Ljava/util/concurrent/CancellationException;I)V

    .line 91
    .line 92
    .line 93
    move-object p0, v7

    .line 94
    move-object v7, v4

    .line 95
    :goto_2
    move-object v8, v3

    .line 96
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 97
    .line 98
    sget-wide v5, Lz;->h:J

    .line 99
    .line 100
    move-object v4, v9

    .line 101
    invoke-virtual/range {v3 .. v8}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 102
    .line 103
    .line 104
    move-result p1

    .line 105
    move-object v0, v3

    .line 106
    move-object v3, v8

    .line 107
    if-eqz p1, :cond_6

    .line 108
    .line 109
    :cond_5
    return-void

    .line 110
    :cond_6
    invoke-virtual {v0, v4, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 111
    .line 112
    .line 113
    move-result-object p1

    .line 114
    if-eq p1, v7, :cond_7

    .line 115
    .line 116
    :goto_3
    move-object p1, p0

    .line 117
    move-object p0, v4

    .line 118
    goto :goto_0

    .line 119
    :cond_7
    move-object v9, v4

    .line 120
    goto :goto_2

    .line 121
    :cond_8
    const-string p0, "Not completed"

    .line 122
    .line 123
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 124
    .line 125
    .line 126
    return-void
.end method

.method public final c()Lf1;
    .registers 1

    .line 1
    iget-object p0, p0, Lz;->d:Lf1;

    .line 2
    .line 3
    return-object p0
.end method

.method public final d(Ljava/lang/Object;)Ljava/lang/Throwable;
    .registers 3

    .line 1
    invoke-super {p0, p1}, Lm3;->d(Ljava/lang/Object;)Ljava/lang/Throwable;

    .line 2
    .line 3
    .line 4
    move-result-object p1

    .line 5
    if-eqz p1, :cond_1

    .line 6
    .line 7
    sget-boolean v0, La3;->b:Z

    .line 8
    .line 9
    if-eqz v0, :cond_0

    .line 10
    .line 11
    iget-object p0, p0, Lz;->d:Lf1;

    .line 12
    .line 13
    instance-of v0, p0, Ly1;

    .line 14
    .line 15
    if-eqz v0, :cond_0

    .line 16
    .line 17
    check-cast p0, Ly1;

    .line 18
    .line 19
    invoke-static {p1, p0}, Lb8;->a(Ljava/lang/Throwable;Ly1;)Ljava/lang/Throwable;

    .line 20
    .line 21
    .line 22
    move-result-object p0

    .line 23
    return-object p0

    .line 24
    :cond_0
    return-object p1

    .line 25
    :cond_1
    const/4 p0, 0x0

    .line 26
    return-object p0
.end method

.method public final e(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    .line 1
    instance-of p0, p1, Ly0;

    .line 2
    .line 3
    if-eqz p0, :cond_0

    .line 4
    .line 5
    check-cast p1, Ly0;

    .line 6
    .line 7
    iget-object p0, p1, Ly0;->a:Ljava/lang/Object;

    .line 8
    .line 9
    return-object p0

    .line 10
    :cond_0
    return-object p1
.end method

.method public final f()Ly1;
    .registers 2

    .line 1
    iget-object p0, p0, Lz;->d:Lf1;

    .line 2
    .line 3
    instance-of v0, p0, Ly1;

    .line 4
    .line 5
    if-eqz v0, :cond_0

    .line 6
    .line 7
    check-cast p0, Ly1;

    .line 8
    .line 9
    return-object p0

    .line 10
    :cond_0
    const/4 p0, 0x0

    .line 11
    return-object p0
.end method

.method public final g()Ll1;
    .registers 1

    .line 1
    iget-object p0, p0, Lz;->e:Ll1;

    .line 2
    .line 3
    return-object p0
.end method

.method public final j(Ljava/lang/Object;)V
    .registers 4

    .line 1
    invoke-static {p1}, Lm7;->a(Ljava/lang/Object;)Ljava/lang/Throwable;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    if-eqz v0, :cond_1

    .line 6
    .line 7
    new-instance p1, La1;

    .line 8
    .line 9
    sget-boolean v1, La3;->b:Z

    .line 10
    .line 11
    if-eqz v1, :cond_0

    .line 12
    .line 13
    invoke-static {v0, p0}, Lb8;->a(Ljava/lang/Throwable;Ly1;)Ljava/lang/Throwable;

    .line 14
    .line 15
    .line 16
    move-result-object v0

    .line 17
    :cond_0
    const/4 v1, 0x0

    .line 18
    invoke-direct {p1, v0, v1}, La1;-><init>(Ljava/lang/Throwable;Z)V

    .line 19
    .line 20
    .line 21
    :cond_1
    iget v0, p0, Lm3;->c:I

    .line 22
    .line 23
    const/4 v1, 0x0

    .line 24
    invoke-virtual {p0, p1, v0, v1}, Lz;->A(Ljava/lang/Object;ILq7;)V

    .line 25
    .line 26
    .line 27
    return-void
.end method

.method public final k(Ly;Ljava/lang/Throwable;)V
    .registers 5

    .line 1
    :try_start_0
    invoke-interface {p1, p2}, Ly;->a(Ljava/lang/Throwable;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 2
    .line 3
    .line 4
    return-void

    .line 5
    :catchall_0
    move-exception p1

    .line 6
    new-instance p2, Lb1;

    .line 7
    .line 8
    new-instance v0, Ljava/lang/StringBuilder;

    .line 9
    .line 10
    const-string v1, "Exception in invokeOnCancellation handler for "

    .line 11
    .line 12
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 13
    .line 14
    .line 15
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 16
    .line 17
    .line 18
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 19
    .line 20
    .line 21
    move-result-object v0

    .line 22
    invoke-direct {p2, v0, p1}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .line 23
    .line 24
    .line 25
    iget-object p0, p0, Lz;->e:Ll1;

    .line 26
    .line 27
    invoke-static {p0, p2}, Ly7;->f(Ll1;Ljava/lang/Throwable;)V

    .line 28
    .line 29
    .line 30
    return-void
.end method

.method public final l(Lq7;Ljava/lang/Throwable;Ljava/lang/Object;)V
    .registers 6

    .line 1
    iget-object v0, p0, Lz;->e:Ll1;

    .line 2
    .line 3
    :try_start_0
    invoke-virtual {p1, p2, p3, v0}, Lq7;->f(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 4
    .line 5
    .line 6
    return-void

    .line 7
    :catchall_0
    move-exception p1

    .line 8
    new-instance p2, Lb1;

    .line 9
    .line 10
    new-instance p3, Ljava/lang/StringBuilder;

    .line 11
    .line 12
    const-string v1, "Exception in resume onCancellation handler for "

    .line 13
    .line 14
    invoke-direct {p3, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 15
    .line 16
    .line 17
    invoke-virtual {p3, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 18
    .line 19
    .line 20
    invoke-virtual {p3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 21
    .line 22
    .line 23
    move-result-object p0

    .line 24
    invoke-direct {p2, p0, p1}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .line 25
    .line 26
    .line 27
    invoke-static {v0, p2}, Ly7;->f(Ll1;Ljava/lang/Throwable;)V

    .line 28
    .line 29
    .line 30
    return-void
.end method

.method public final m(Lu7;Ljava/lang/Throwable;)V
    .registers 6

    .line 1
    iget-object p2, p0, Lz;->e:Ll1;

    .line 2
    .line 3
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 4
    .line 5
    sget-wide v1, Lz;->f:J

    .line 6
    .line 7
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 8
    .line 9
    .line 10
    move-result v0

    .line 11
    const v1, 0x1fffffff

    .line 12
    .line 13
    .line 14
    and-int/2addr v0, v1

    .line 15
    if-eq v0, v1, :cond_0

    .line 16
    .line 17
    :try_start_0
    invoke-virtual {p1, v0, p2}, Lu7;->h(ILl1;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 18
    .line 19
    .line 20
    return-void

    .line 21
    :catchall_0
    move-exception p1

    .line 22
    new-instance v0, Lb1;

    .line 23
    .line 24
    new-instance v1, Ljava/lang/StringBuilder;

    .line 25
    .line 26
    const-string v2, "Exception in invokeOnCancellation handler for "

    .line 27
    .line 28
    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 29
    .line 30
    .line 31
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 32
    .line 33
    .line 34
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 35
    .line 36
    .line 37
    move-result-object p0

    .line 38
    invoke-direct {v0, p0, p1}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .line 39
    .line 40
    .line 41
    invoke-static {p2, v0}, Ly7;->f(Ll1;Ljava/lang/Throwable;)V

    .line 42
    .line 43
    .line 44
    return-void

    .line 45
    :cond_0
    const-string p0, "The index for Segment.onCancellation(..) is broken"

    .line 46
    .line 47
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 48
    .line 49
    .line 50
    return-void
.end method

.method public final n(Ljava/lang/Throwable;)V
    .registers 11

    .line 1
    :goto_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Lz;->h:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object v7

    .line 9
    instance-of v0, v7, La7;

    .line 10
    .line 11
    if-nez v0, :cond_0

    .line 12
    .line 13
    return-void

    .line 14
    :cond_0
    new-instance v8, La0;

    .line 15
    .line 16
    instance-of v0, v7, Ly;

    .line 17
    .line 18
    if-nez v0, :cond_1

    .line 19
    .line 20
    instance-of v0, v7, Lu7;

    .line 21
    .line 22
    if-nez v0, :cond_1

    .line 23
    .line 24
    const/4 v0, 0x0

    .line 25
    goto :goto_1

    .line 26
    :cond_1
    const/4 v0, 0x1

    .line 27
    :goto_1
    if-nez p1, :cond_2

    .line 28
    .line 29
    new-instance v3, Ljava/util/concurrent/CancellationException;

    .line 30
    .line 31
    new-instance v4, Ljava/lang/StringBuilder;

    .line 32
    .line 33
    const-string v5, "Continuation "

    .line 34
    .line 35
    invoke-direct {v4, v5}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 36
    .line 37
    .line 38
    invoke-virtual {v4, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 39
    .line 40
    .line 41
    const-string v5, " was cancelled normally"

    .line 42
    .line 43
    invoke-virtual {v4, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 44
    .line 45
    .line 46
    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 47
    .line 48
    .line 49
    move-result-object v4

    .line 50
    invoke-direct {v3, v4}, Ljava/util/concurrent/CancellationException;-><init>(Ljava/lang/String;)V

    .line 51
    .line 52
    .line 53
    goto :goto_2

    .line 54
    :cond_2
    move-object v3, p1

    .line 55
    :goto_2
    invoke-direct {v8, v3, v0}, La1;-><init>(Ljava/lang/Throwable;Z)V

    .line 56
    .line 57
    .line 58
    :goto_3
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 59
    .line 60
    sget-wide v5, Lz;->h:J

    .line 61
    .line 62
    move-object v4, p0

    .line 63
    invoke-virtual/range {v3 .. v8}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 64
    .line 65
    .line 66
    move-result p0

    .line 67
    if-eqz p0, :cond_6

    .line 68
    .line 69
    move-object p0, v7

    .line 70
    check-cast p0, La7;

    .line 71
    .line 72
    instance-of v0, p0, Ly;

    .line 73
    .line 74
    if-eqz v0, :cond_3

    .line 75
    .line 76
    check-cast v7, Ly;

    .line 77
    .line 78
    invoke-virtual {v4, v7, p1}, Lz;->k(Ly;Ljava/lang/Throwable;)V

    .line 79
    .line 80
    .line 81
    goto :goto_4

    .line 82
    :cond_3
    instance-of p0, p0, Lu7;

    .line 83
    .line 84
    if-eqz p0, :cond_4

    .line 85
    .line 86
    check-cast v7, Lu7;

    .line 87
    .line 88
    invoke-virtual {v4, v7, p1}, Lz;->m(Lu7;Ljava/lang/Throwable;)V

    .line 89
    .line 90
    .line 91
    :cond_4
    :goto_4
    invoke-virtual {v4}, Lz;->w()Z

    .line 92
    .line 93
    .line 94
    move-result p0

    .line 95
    if-nez p0, :cond_5

    .line 96
    .line 97
    invoke-virtual {v4}, Lz;->o()V

    .line 98
    .line 99
    .line 100
    :cond_5
    iget p0, v4, Lm3;->c:I

    .line 101
    .line 102
    invoke-virtual {v4, p0}, Lz;->q(I)V

    .line 103
    .line 104
    .line 105
    return-void

    .line 106
    :cond_6
    invoke-virtual {v3, v4, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 107
    .line 108
    .line 109
    move-result-object p0

    .line 110
    if-eq p0, v7, :cond_7

    .line 111
    .line 112
    move-object p0, v4

    .line 113
    goto :goto_0

    .line 114
    :cond_7
    move-object p0, v4

    .line 115
    goto :goto_3
.end method

.method public final o()V
    .registers 5

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Lz;->g:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object v3

    .line 9
    check-cast v3, Lo3;

    .line 10
    .line 11
    if-nez v3, :cond_0

    .line 12
    .line 13
    return-void

    .line 14
    :cond_0
    invoke-interface {v3}, Lo3;->b()V

    .line 15
    .line 16
    .line 17
    sget-object v3, Lz6;->b:Lz6;

    .line 18
    .line 19
    invoke-virtual {v0, p0, v1, v2, v3}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 20
    .line 21
    .line 22
    return-void
.end method

.method public final p()Ljava/lang/StackTraceElement;
    .registers 1

    .line 1
    const/4 p0, 0x0

    .line 2
    return-object p0
.end method

.method public final q(I)V
    .registers 8

    .line 1
    :goto_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v2, Lz;->f:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v2, v3}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 6
    .line 7
    .line 8
    move-result v4

    .line 9
    shr-int/lit8 v1, v4, 0x1d

    .line 10
    .line 11
    if-eqz v1, :cond_9

    .line 12
    .line 13
    const/4 v2, 0x1

    .line 14
    if-ne v1, v2, :cond_8

    .line 15
    .line 16
    sget-boolean v0, La3;->a:Z

    .line 17
    .line 18
    const/4 v0, 0x4

    .line 19
    const/4 v1, 0x0

    .line 20
    if-ne p1, v0, :cond_0

    .line 21
    .line 22
    move v0, v2

    .line 23
    goto :goto_1

    .line 24
    :cond_0
    move v0, v1

    .line 25
    :goto_1
    iget-object v3, p0, Lz;->d:Lf1;

    .line 26
    .line 27
    if-nez v0, :cond_7

    .line 28
    .line 29
    instance-of v4, v3, Lk3;

    .line 30
    .line 31
    if-eqz v4, :cond_7

    .line 32
    .line 33
    const/4 v4, 0x2

    .line 34
    if-eq p1, v2, :cond_1

    .line 35
    .line 36
    if-eq p1, v4, :cond_1

    .line 37
    .line 38
    move p1, v1

    .line 39
    goto :goto_2

    .line 40
    :cond_1
    move p1, v2

    .line 41
    :goto_2
    iget v5, p0, Lm3;->c:I

    .line 42
    .line 43
    if-eq v5, v2, :cond_2

    .line 44
    .line 45
    if-ne v5, v4, :cond_3

    .line 46
    .line 47
    :cond_2
    move v1, v2

    .line 48
    :cond_3
    if-ne p1, v1, :cond_7

    .line 49
    .line 50
    move-object p1, v3

    .line 51
    check-cast p1, Lk3;

    .line 52
    .line 53
    iget-object v1, p1, Lk3;->d:Lo1;

    .line 54
    .line 55
    iget-object p1, p1, Lk3;->e:Lg1;

    .line 56
    .line 57
    invoke-interface {p1}, Lf1;->g()Ll1;

    .line 58
    .line 59
    .line 60
    move-result-object p1

    .line 61
    :try_start_0
    invoke-virtual {v1}, Lo1;->j()Z

    .line 62
    .line 63
    .line 64
    move-result v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_3

    .line 65
    if-eqz v0, :cond_4

    .line 66
    .line 67
    :try_start_1
    invoke-virtual {v1, p1, p0}, Lo1;->h(Ll1;Lm3;)V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 68
    .line 69
    .line 70
    return-void

    .line 71
    :catchall_0
    move-exception v0

    .line 72
    move-object p0, v0

    .line 73
    new-instance v0, Lj3;

    .line 74
    .line 75
    invoke-direct {v0, p0, v1, p1}, Lj3;-><init>(Ljava/lang/Throwable;Lo1;Ll1;)V

    .line 76
    .line 77
    .line 78
    throw v0

    .line 79
    :cond_4
    invoke-static {}, Ls8;->a()Lx3;

    .line 80
    .line 81
    .line 82
    move-result-object p1

    .line 83
    iget-wide v0, p1, Lx3;->d:J

    .line 84
    .line 85
    const-wide v4, 0x100000000L

    .line 86
    .line 87
    .line 88
    .line 89
    .line 90
    cmp-long v0, v0, v4

    .line 91
    .line 92
    if-ltz v0, :cond_5

    .line 93
    .line 94
    invoke-virtual {p1, p0}, Lx3;->p(Lm3;)V

    .line 95
    .line 96
    .line 97
    return-void

    .line 98
    :cond_5
    invoke-virtual {p1, v2}, Lx3;->q(Z)V

    .line 99
    .line 100
    .line 101
    :try_start_2
    invoke-static {p0, v3, v2}, Ly7;->i(Lz;Lf1;Z)V

    .line 102
    .line 103
    .line 104
    :cond_6
    invoke-virtual {p1}, Lx3;->s()Z

    .line 105
    .line 106
    .line 107
    move-result v0
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    .line 108
    if-nez v0, :cond_6

    .line 109
    .line 110
    goto :goto_3

    .line 111
    :catchall_1
    move-exception v0

    .line 112
    :try_start_3
    invoke-virtual {p0, v0}, Lm3;->h(Ljava/lang/Throwable;)V
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_2

    .line 113
    .line 114
    .line 115
    :goto_3
    invoke-virtual {p1, v2}, Lx3;->o(Z)V

    .line 116
    .line 117
    .line 118
    goto :goto_4

    .line 119
    :catchall_2
    move-exception v0

    .line 120
    move-object p0, v0

    .line 121
    invoke-virtual {p1, v2}, Lx3;->o(Z)V

    .line 122
    .line 123
    .line 124
    throw p0

    .line 125
    :catchall_3
    move-exception v0

    .line 126
    move-object p0, v0

    .line 127
    new-instance v0, Lj3;

    .line 128
    .line 129
    invoke-direct {v0, p0, v1, p1}, Lj3;-><init>(Ljava/lang/Throwable;Lo1;Ll1;)V

    .line 130
    .line 131
    .line 132
    throw v0

    .line 133
    :cond_7
    invoke-static {p0, v3, v0}, Ly7;->i(Lz;Lf1;Z)V

    .line 134
    .line 135
    .line 136
    return-void

    .line 137
    :cond_8
    const-string p0, "Already resumed"

    .line 138
    .line 139
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 140
    .line 141
    .line 142
    return-void

    .line 143
    :cond_9
    const v1, 0x1fffffff

    .line 144
    .line 145
    .line 146
    and-int/2addr v1, v4

    .line 147
    const/high16 v5, 0x40000000    # 2.0f

    .line 148
    .line 149
    add-int/2addr v5, v1

    .line 150
    move-object v1, p0

    .line 151
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapInt(Ljava/lang/Object;JII)Z

    .line 152
    .line 153
    .line 154
    move-result p0

    .line 155
    if-eqz p0, :cond_a

    .line 156
    .line 157
    :goto_4
    return-void

    .line 158
    :cond_a
    move-object p0, v1

    .line 159
    goto/16 :goto_0
.end method

.method public r(Lj6;)Ljava/lang/Throwable;
    .registers 2

    .line 1
    invoke-virtual {p1}, Lj6;->d()Ljava/util/concurrent/CancellationException;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public final s()Ljava/lang/Object;
    .registers 8

    .line 1
    invoke-virtual {p0}, Lz;->w()Z

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    :goto_0
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 6
    .line 7
    sget-wide v3, Lz;->f:J

    .line 8
    .line 9
    invoke-virtual {v1, p0, v3, v4}, Lsun/misc/Unsafe;->getIntVolatile(Ljava/lang/Object;J)I

    .line 10
    .line 11
    .line 12
    move-result v5

    .line 13
    shr-int/lit8 v2, v5, 0x1d

    .line 14
    .line 15
    if-eqz v2, :cond_7

    .line 16
    .line 17
    const/4 v3, 0x2

    .line 18
    if-ne v2, v3, :cond_6

    .line 19
    .line 20
    if-eqz v0, :cond_0

    .line 21
    .line 22
    invoke-virtual {p0}, Lz;->z()V

    .line 23
    .line 24
    .line 25
    :cond_0
    sget-wide v4, Lz;->h:J

    .line 26
    .line 27
    invoke-virtual {v1, p0, v4, v5}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 28
    .line 29
    .line 30
    move-result-object v0

    .line 31
    instance-of v1, v0, La1;

    .line 32
    .line 33
    if-eqz v1, :cond_2

    .line 34
    .line 35
    check-cast v0, La1;

    .line 36
    .line 37
    iget-object v0, v0, La1;->a:Ljava/lang/Throwable;

    .line 38
    .line 39
    sget-boolean v1, La3;->b:Z

    .line 40
    .line 41
    if-eqz v1, :cond_1

    .line 42
    .line 43
    invoke-static {v0, p0}, Lb8;->a(Ljava/lang/Throwable;Ly1;)Ljava/lang/Throwable;

    .line 44
    .line 45
    .line 46
    move-result-object v0

    .line 47
    :cond_1
    throw v0

    .line 48
    :cond_2
    iget v1, p0, Lm3;->c:I

    .line 49
    .line 50
    const/4 v2, 0x1

    .line 51
    if-eq v1, v2, :cond_3

    .line 52
    .line 53
    if-ne v1, v3, :cond_5

    .line 54
    .line 55
    :cond_3
    iget-object v1, p0, Lz;->e:Ll1;

    .line 56
    .line 57
    sget-object v2, Lh1;->d:Lh1;

    .line 58
    .line 59
    invoke-interface {v1, v2}, Ll1;->b(Lk1;)Lj1;

    .line 60
    .line 61
    .line 62
    move-result-object v1

    .line 63
    check-cast v1, Lc6;

    .line 64
    .line 65
    if-eqz v1, :cond_5

    .line 66
    .line 67
    invoke-interface {v1}, Lc6;->a()Z

    .line 68
    .line 69
    .line 70
    move-result v2

    .line 71
    if-nez v2, :cond_5

    .line 72
    .line 73
    invoke-interface {v1}, Lc6;->d()Ljava/util/concurrent/CancellationException;

    .line 74
    .line 75
    .line 76
    move-result-object v0

    .line 77
    invoke-virtual {p0, v0}, Lz;->b(Ljava/util/concurrent/CancellationException;)V

    .line 78
    .line 79
    .line 80
    sget-boolean v1, La3;->b:Z

    .line 81
    .line 82
    if-eqz v1, :cond_4

    .line 83
    .line 84
    invoke-static {v0, p0}, Lb8;->a(Ljava/lang/Throwable;Ly1;)Ljava/lang/Throwable;

    .line 85
    .line 86
    .line 87
    move-result-object v0

    .line 88
    :cond_4
    throw v0

    .line 89
    :cond_5
    invoke-virtual {p0, v0}, Lz;->e(Ljava/lang/Object;)Ljava/lang/Object;

    .line 90
    .line 91
    .line 92
    move-result-object p0

    .line 93
    return-object p0

    .line 94
    :cond_6
    const-string p0, "Already suspended"

    .line 95
    .line 96
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 97
    .line 98
    .line 99
    const/4 p0, 0x0

    .line 100
    return-object p0

    .line 101
    :cond_7
    const v2, 0x1fffffff

    .line 102
    .line 103
    .line 104
    and-int/2addr v2, v5

    .line 105
    const/high16 v6, 0x20000000

    .line 106
    .line 107
    add-int/2addr v6, v2

    .line 108
    move-object v2, p0

    .line 109
    invoke-virtual/range {v1 .. v6}, Lsun/misc/Unsafe;->compareAndSwapInt(Ljava/lang/Object;JII)Z

    .line 110
    .line 111
    .line 112
    move-result p0

    .line 113
    if-eqz p0, :cond_a

    .line 114
    .line 115
    sget-wide v3, Lz;->g:J

    .line 116
    .line 117
    invoke-virtual {v1, v2, v3, v4}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 118
    .line 119
    .line 120
    move-result-object p0

    .line 121
    check-cast p0, Lo3;

    .line 122
    .line 123
    if-nez p0, :cond_8

    .line 124
    .line 125
    invoke-virtual {v2}, Lz;->u()Lo3;

    .line 126
    .line 127
    .line 128
    :cond_8
    if-eqz v0, :cond_9

    .line 129
    .line 130
    invoke-virtual {v2}, Lz;->z()V

    .line 131
    .line 132
    .line 133
    :cond_9
    sget-object p0, Lx1;->b:Lx1;

    .line 134
    .line 135
    return-object p0

    .line 136
    :cond_a
    move-object p0, v2

    .line 137
    goto/16 :goto_0
.end method

.method public final t()V
    .registers 5

    .line 1
    invoke-virtual {p0}, Lz;->u()Lo3;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    if-eqz v0, :cond_0

    .line 6
    .line 7
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 8
    .line 9
    sget-wide v2, Lz;->h:J

    .line 10
    .line 11
    invoke-virtual {v1, p0, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 12
    .line 13
    .line 14
    move-result-object v2

    .line 15
    instance-of v2, v2, La7;

    .line 16
    .line 17
    if-nez v2, :cond_0

    .line 18
    .line 19
    invoke-interface {v0}, Lo3;->b()V

    .line 20
    .line 21
    .line 22
    sget-object v0, Lz6;->b:Lz6;

    .line 23
    .line 24
    sget-wide v2, Lz;->g:J

    .line 25
    .line 26
    invoke-virtual {v1, p0, v2, v3, v0}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 27
    .line 28
    .line 29
    :cond_0
    return-void
.end method

.method public final toString()Ljava/lang/String;
    .registers 5

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    invoke-virtual {p0}, Lz;->y()Ljava/lang/String;

    .line 4
    .line 5
    .line 6
    move-result-object v1

    .line 7
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 8
    .line 9
    .line 10
    const/16 v1, 0x28

    .line 11
    .line 12
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 13
    .line 14
    .line 15
    iget-object v1, p0, Lz;->d:Lf1;

    .line 16
    .line 17
    invoke-static {v1}, Lc3;->i(Lf1;)Ljava/lang/String;

    .line 18
    .line 19
    .line 20
    move-result-object v1

    .line 21
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 22
    .line 23
    .line 24
    const-string v1, "){"

    .line 25
    .line 26
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 27
    .line 28
    .line 29
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 30
    .line 31
    sget-wide v2, Lz;->h:J

    .line 32
    .line 33
    invoke-virtual {v1, p0, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 34
    .line 35
    .line 36
    move-result-object v1

    .line 37
    instance-of v2, v1, La7;

    .line 38
    .line 39
    if-eqz v2, :cond_0

    .line 40
    .line 41
    const-string v1, "Active"

    .line 42
    .line 43
    goto :goto_0

    .line 44
    :cond_0
    instance-of v1, v1, La0;

    .line 45
    .line 46
    if-eqz v1, :cond_1

    .line 47
    .line 48
    const-string v1, "Cancelled"

    .line 49
    .line 50
    goto :goto_0

    .line 51
    :cond_1
    const-string v1, "Completed"

    .line 52
    .line 53
    :goto_0
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 54
    .line 55
    .line 56
    const-string v1, "}@"

    .line 57
    .line 58
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 59
    .line 60
    .line 61
    invoke-static {p0}, Lc3;->d(Ljava/lang/Object;)Ljava/lang/String;

    .line 62
    .line 63
    .line 64
    move-result-object p0

    .line 65
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 66
    .line 67
    .line 68
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 69
    .line 70
    .line 71
    move-result-object p0

    .line 72
    return-object p0
.end method

.method public final u()Lo3;
    .registers 10

    .line 1
    iget-object v0, p0, Lz;->e:Ll1;

    .line 2
    .line 3
    sget-object v1, Lh1;->d:Lh1;

    .line 4
    .line 5
    invoke-interface {v0, v1}, Ll1;->b(Lk1;)Lj1;

    .line 6
    .line 7
    .line 8
    move-result-object v0

    .line 9
    check-cast v0, Lc6;

    .line 10
    .line 11
    if-nez v0, :cond_0

    .line 12
    .line 13
    const/4 p0, 0x0

    .line 14
    return-object p0

    .line 15
    :cond_0
    new-instance v1, Lg0;

    .line 16
    .line 17
    invoke-direct {v1, p0}, Lg0;-><init>(Lz;)V

    .line 18
    .line 19
    .line 20
    const/4 v2, 0x1

    .line 21
    invoke-static {v0, v2, v1}, Ly7;->g(Lc6;ZLf6;)Lo3;

    .line 22
    .line 23
    .line 24
    move-result-object v8

    .line 25
    :goto_0
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 26
    .line 27
    sget-wide v5, Lz;->g:J

    .line 28
    .line 29
    const/4 v7, 0x0

    .line 30
    move-object v4, p0

    .line 31
    invoke-virtual/range {v3 .. v8}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 32
    .line 33
    .line 34
    move-result p0

    .line 35
    if-nez p0, :cond_1

    .line 36
    .line 37
    invoke-virtual {v3, v4, v5, v6}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 38
    .line 39
    .line 40
    move-result-object p0

    .line 41
    if-eqz p0, :cond_2

    .line 42
    .line 43
    :cond_1
    return-object v8

    .line 44
    :cond_2
    move-object p0, v4

    .line 45
    goto :goto_0
.end method

.method public final v(La7;)V
    .registers 12

    .line 1
    sget-boolean v0, La3;->a:Z

    .line 2
    .line 3
    :goto_0
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 4
    .line 5
    sget-wide v2, Lz;->h:J

    .line 6
    .line 7
    invoke-virtual {v1, p0, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object v8

    .line 11
    instance-of v0, v8, Lf;

    .line 12
    .line 13
    if-eqz v0, :cond_0

    .line 14
    .line 15
    :goto_1
    sget-object v4, Li;->a:Lsun/misc/Unsafe;

    .line 16
    .line 17
    sget-wide v6, Lz;->h:J

    .line 18
    .line 19
    move-object v5, p0

    .line 20
    move-object v9, p1

    .line 21
    invoke-virtual/range {v4 .. v9}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 22
    .line 23
    .line 24
    move-result p0

    .line 25
    move-object p1, v5

    .line 26
    move-object v0, v9

    .line 27
    if-nez p0, :cond_9

    .line 28
    .line 29
    invoke-virtual {v4, p1, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 30
    .line 31
    .line 32
    move-result-object p0

    .line 33
    if-ne p0, v8, :cond_6

    .line 34
    .line 35
    move-object p0, p1

    .line 36
    move-object p1, v0

    .line 37
    goto :goto_1

    .line 38
    :cond_0
    move-object v0, p1

    .line 39
    move-object p1, p0

    .line 40
    instance-of p0, v8, Ly;

    .line 41
    .line 42
    const/4 v7, 0x0

    .line 43
    if-nez p0, :cond_c

    .line 44
    .line 45
    instance-of p0, v8, Lu7;

    .line 46
    .line 47
    if-nez p0, :cond_c

    .line 48
    .line 49
    instance-of p0, v8, La1;

    .line 50
    .line 51
    if-eqz p0, :cond_3

    .line 52
    .line 53
    move-object v2, v8

    .line 54
    check-cast v2, La1;

    .line 55
    .line 56
    const/4 v6, 0x1

    .line 57
    sget-wide v3, La1;->b:J

    .line 58
    .line 59
    const/4 v5, 0x0

    .line 60
    invoke-virtual/range {v1 .. v6}, Lsun/misc/Unsafe;->compareAndSwapInt(Ljava/lang/Object;JII)Z

    .line 61
    .line 62
    .line 63
    move-result p0

    .line 64
    if-eqz p0, :cond_2

    .line 65
    .line 66
    instance-of p0, v8, La0;

    .line 67
    .line 68
    if-eqz p0, :cond_9

    .line 69
    .line 70
    iget-object p0, v2, La1;->a:Ljava/lang/Throwable;

    .line 71
    .line 72
    instance-of v1, v0, Ly;

    .line 73
    .line 74
    if-eqz v1, :cond_1

    .line 75
    .line 76
    check-cast v0, Ly;

    .line 77
    .line 78
    invoke-virtual {p1, v0, p0}, Lz;->k(Ly;Ljava/lang/Throwable;)V

    .line 79
    .line 80
    .line 81
    return-void

    .line 82
    :cond_1
    check-cast v0, Lu7;

    .line 83
    .line 84
    invoke-virtual {p1, v0, p0}, Lz;->m(Lu7;Ljava/lang/Throwable;)V

    .line 85
    .line 86
    .line 87
    return-void

    .line 88
    :cond_2
    invoke-static {v0, v8}, Lz;->x(La7;Ljava/lang/Object;)V

    .line 89
    .line 90
    .line 91
    throw v7

    .line 92
    :cond_3
    instance-of p0, v8, Ly0;

    .line 93
    .line 94
    if-eqz p0, :cond_8

    .line 95
    .line 96
    move-object p0, v8

    .line 97
    check-cast p0, Ly0;

    .line 98
    .line 99
    iget-object v1, p0, Ly0;->b:Ly;

    .line 100
    .line 101
    if-nez v1, :cond_7

    .line 102
    .line 103
    instance-of v1, v0, Lu7;

    .line 104
    .line 105
    if-nez v1, :cond_9

    .line 106
    .line 107
    move-object v1, v0

    .line 108
    check-cast v1, Ly;

    .line 109
    .line 110
    iget-object v4, p0, Ly0;->e:Ljava/lang/Throwable;

    .line 111
    .line 112
    if-eqz v4, :cond_4

    .line 113
    .line 114
    invoke-virtual {p1, v1, v4}, Lz;->k(Ly;Ljava/lang/Throwable;)V

    .line 115
    .line 116
    .line 117
    return-void

    .line 118
    :cond_4
    const/16 v4, 0x1d

    .line 119
    .line 120
    invoke-static {p0, v1, v7, v4}, Ly0;->a(Ly0;Ly;Ljava/util/concurrent/CancellationException;I)Ly0;

    .line 121
    .line 122
    .line 123
    move-result-object v9

    .line 124
    :cond_5
    sget-object v4, Li;->a:Lsun/misc/Unsafe;

    .line 125
    .line 126
    sget-wide v6, Lz;->h:J

    .line 127
    .line 128
    move-object v5, p1

    .line 129
    invoke-virtual/range {v4 .. v9}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 130
    .line 131
    .line 132
    move-result p0

    .line 133
    if-nez p0, :cond_9

    .line 134
    .line 135
    invoke-virtual {v4, p1, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 136
    .line 137
    .line 138
    move-result-object p0

    .line 139
    if-eq p0, v8, :cond_5

    .line 140
    .line 141
    :cond_6
    move-object v5, p1

    .line 142
    goto :goto_3

    .line 143
    :cond_7
    invoke-static {v0, v8}, Lz;->x(La7;Ljava/lang/Object;)V

    .line 144
    .line 145
    .line 146
    throw v7

    .line 147
    :cond_8
    instance-of p0, v0, Lu7;

    .line 148
    .line 149
    if-nez p0, :cond_9

    .line 150
    .line 151
    move-object v6, v0

    .line 152
    check-cast v6, Ly;

    .line 153
    .line 154
    new-instance v4, Ly0;

    .line 155
    .line 156
    move-object v5, v8

    .line 157
    const/4 v8, 0x0

    .line 158
    const/16 v9, 0x1c

    .line 159
    .line 160
    const/4 v7, 0x0

    .line 161
    invoke-direct/range {v4 .. v9}, Ly0;-><init>(Ljava/lang/Object;Ly;Lq7;Ljava/util/concurrent/CancellationException;I)V

    .line 162
    .line 163
    .line 164
    move-object v8, v5

    .line 165
    :goto_2
    move-object v9, v4

    .line 166
    sget-object v4, Li;->a:Lsun/misc/Unsafe;

    .line 167
    .line 168
    sget-wide v6, Lz;->h:J

    .line 169
    .line 170
    move-object v5, p1

    .line 171
    invoke-virtual/range {v4 .. v9}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 172
    .line 173
    .line 174
    move-result p0

    .line 175
    move-object p1, v4

    .line 176
    move-object v4, v9

    .line 177
    if-eqz p0, :cond_a

    .line 178
    .line 179
    :cond_9
    return-void

    .line 180
    :cond_a
    invoke-virtual {p1, v5, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 181
    .line 182
    .line 183
    move-result-object p0

    .line 184
    if-eq p0, v8, :cond_b

    .line 185
    .line 186
    :goto_3
    move-object p1, v0

    .line 187
    move-object p0, v5

    .line 188
    goto/16 :goto_0

    .line 189
    .line 190
    :cond_b
    move-object p1, v5

    .line 191
    goto :goto_2

    .line 192
    :cond_c
    invoke-static {v0, v8}, Lz;->x(La7;Ljava/lang/Object;)V

    .line 193
    .line 194
    .line 195
    throw v7
.end method

.method public final w()Z
    .registers 4

    .line 1
    iget v0, p0, Lm3;->c:I

    .line 2
    .line 3
    const/4 v1, 0x2

    .line 4
    if-ne v0, v1, :cond_0

    .line 5
    .line 6
    iget-object p0, p0, Lz;->d:Lf1;

    .line 7
    .line 8
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 9
    .line 10
    .line 11
    check-cast p0, Lk3;

    .line 12
    .line 13
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 14
    .line 15
    sget-wide v1, Lk3;->h:J

    .line 16
    .line 17
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 18
    .line 19
    .line 20
    move-result-object p0

    .line 21
    if-eqz p0, :cond_0

    .line 22
    .line 23
    const/4 p0, 0x1

    .line 24
    return p0

    .line 25
    :cond_0
    const/4 p0, 0x0

    .line 26
    return p0
.end method

.method public y()Ljava/lang/String;
    .registers 1

    .line 1
    const-string p0, "CancellableContinuation"

    .line 2
    .line 3
    return-object p0
.end method

.method public final z()V
    .registers 11

    .line 1
    iget-object v0, p0, Lz;->d:Lf1;

    .line 2
    .line 3
    instance-of v1, v0, Lk3;

    .line 4
    .line 5
    const/4 v2, 0x0

    .line 6
    if-eqz v1, :cond_0

    .line 7
    .line 8
    check-cast v0, Lk3;

    .line 9
    .line 10
    move-object v4, v0

    .line 11
    goto :goto_0

    .line 12
    :cond_0
    move-object v4, v2

    .line 13
    :goto_0
    if-eqz v4, :cond_7

    .line 14
    .line 15
    sget-wide v0, Lk3;->h:J

    .line 16
    .line 17
    :goto_1
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 18
    .line 19
    invoke-virtual {v3, v4, v0, v1}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 20
    .line 21
    .line 22
    move-result-object v7

    .line 23
    move-object v3, v7

    .line 24
    sget-object v7, Lc3;->c:Lp2;

    .line 25
    .line 26
    if-ne v3, v7, :cond_2

    .line 27
    .line 28
    :goto_2
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 29
    .line 30
    sget-wide v5, Lk3;->h:J

    .line 31
    .line 32
    move-object v8, p0

    .line 33
    invoke-virtual/range {v3 .. v8}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 34
    .line 35
    .line 36
    move-result p0

    .line 37
    move-object v9, v8

    .line 38
    if-nez p0, :cond_4

    .line 39
    .line 40
    invoke-virtual {v3, v4, v0, v1}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 41
    .line 42
    .line 43
    move-result-object p0

    .line 44
    if-eq p0, v7, :cond_1

    .line 45
    .line 46
    move-object p0, v9

    .line 47
    goto :goto_1

    .line 48
    :cond_1
    move-object p0, v9

    .line 49
    goto :goto_2

    .line 50
    :cond_2
    move-object v9, p0

    .line 51
    instance-of p0, v3, Ljava/lang/Throwable;

    .line 52
    .line 53
    move-object v7, v3

    .line 54
    if-eqz p0, :cond_6

    .line 55
    .line 56
    :cond_3
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 57
    .line 58
    sget-wide v5, Lk3;->h:J

    .line 59
    .line 60
    const/4 v8, 0x0

    .line 61
    invoke-virtual/range {v3 .. v8}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 62
    .line 63
    .line 64
    move-result p0

    .line 65
    if-eqz p0, :cond_5

    .line 66
    .line 67
    move-object v2, v7

    .line 68
    check-cast v2, Ljava/lang/Throwable;

    .line 69
    .line 70
    :cond_4
    if-eqz v2, :cond_7

    .line 71
    .line 72
    invoke-virtual {v9}, Lz;->o()V

    .line 73
    .line 74
    .line 75
    invoke-virtual {v9, v2}, Lz;->n(Ljava/lang/Throwable;)V

    .line 76
    .line 77
    .line 78
    return-void

    .line 79
    :cond_5
    invoke-virtual {v3, v4, v0, v1}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 80
    .line 81
    .line 82
    move-result-object p0

    .line 83
    if-eq p0, v7, :cond_3

    .line 84
    .line 85
    new-instance p0, Ljava/lang/IllegalArgumentException;

    .line 86
    .line 87
    const-string v0, "Failed requirement."

    .line 88
    .line 89
    invoke-direct {p0, v0}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 90
    .line 91
    .line 92
    throw p0

    .line 93
    :cond_6
    const-string p0, "Inconsistent state "

    .line 94
    .line 95
    invoke-static {p0, v7}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 96
    .line 97
    .line 98
    :cond_7
    return-void
.end method
