.class public abstract Ly2;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"

# interfaces
.implements Lr2;


# static fields
.field public static final synthetic a:J

.field public static final synthetic b:J


# instance fields
.field private volatile synthetic _parentHandle$volatile:Ljava/lang/Object;

.field private volatile synthetic _state$volatile:Ljava/lang/Object;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 1
    sget-object v0, Lj;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    const-class v1, Ly2;

    .line 4
    .line 5
    const-string v2, "_state$volatile"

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
    sput-wide v2, Ly2;->b:J

    .line 16
    .line 17
    const-string v2, "_parentHandle$volatile"

    .line 18
    .line 19
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 20
    .line 21
    .line 22
    move-result-object v1

    .line 23
    invoke-virtual {v0, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 24
    .line 25
    .line 26
    move-result-wide v0

    .line 27
    sput-wide v0, Ly2;->a:J

    .line 28
    .line 29
    return-void
.end method

.method public constructor <init>()V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    sget-object v0, Lf;->g:Ll1;

    .line 5
    .line 6
    iput-object v0, p0, Ly2;->_state$volatile:Ljava/lang/Object;

    .line 7
    .line 8
    return-void
.end method

.method public static g(Ljava/lang/Throwable;Ljava/util/ArrayList;)V
    .registers 8

    .line 1
    invoke-interface {p1}, Ljava/util/List;->size()I

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    const/4 v1, 0x1

    .line 6
    if-le v0, v1, :cond_3

    .line 7
    .line 8
    invoke-interface {p1}, Ljava/util/List;->size()I

    .line 9
    .line 10
    .line 11
    move-result v0

    .line 12
    new-instance v1, Ljava/util/IdentityHashMap;

    .line 13
    .line 14
    invoke-direct {v1, v0}, Ljava/util/IdentityHashMap;-><init>(I)V

    .line 15
    .line 16
    .line 17
    invoke-static {v1}, Ljava/util/Collections;->newSetFromMap(Ljava/util/Map;)Ljava/util/Set;

    .line 18
    .line 19
    .line 20
    move-result-object v0

    .line 21
    sget-boolean v1, Li1;->b:Z

    .line 22
    .line 23
    if-nez v1, :cond_0

    .line 24
    .line 25
    move-object v1, p0

    .line 26
    goto :goto_0

    .line 27
    :cond_0
    invoke-static {p0}, Lu6;->a(Ljava/lang/Throwable;)Ljava/lang/Throwable;

    .line 28
    .line 29
    .line 30
    move-result-object v1

    .line 31
    :goto_0
    invoke-virtual {p1}, Ljava/util/ArrayList;->size()I

    .line 32
    .line 33
    .line 34
    move-result v2

    .line 35
    const/4 v3, 0x0

    .line 36
    :cond_1
    :goto_1
    if-ge v3, v2, :cond_3

    .line 37
    .line 38
    invoke-virtual {p1, v3}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 39
    .line 40
    .line 41
    move-result-object v4

    .line 42
    add-int/lit8 v3, v3, 0x1

    .line 43
    .line 44
    check-cast v4, Ljava/lang/Throwable;

    .line 45
    .line 46
    sget-boolean v5, Li1;->b:Z

    .line 47
    .line 48
    if-eqz v5, :cond_2

    .line 49
    .line 50
    invoke-static {v4}, Lu6;->a(Ljava/lang/Throwable;)Ljava/lang/Throwable;

    .line 51
    .line 52
    .line 53
    move-result-object v4

    .line 54
    :cond_2
    if-eq v4, p0, :cond_1

    .line 55
    .line 56
    if-eq v4, v1, :cond_1

    .line 57
    .line 58
    instance-of v5, v4, Ljava/util/concurrent/CancellationException;

    .line 59
    .line 60
    if-nez v5, :cond_1

    .line 61
    .line 62
    invoke-interface {v0, v4}, Ljava/util/Set;->add(Ljava/lang/Object;)Z

    .line 63
    .line 64
    .line 65
    move-result v5

    .line 66
    if-eqz v5, :cond_1

    .line 67
    .line 68
    invoke-static {p0, v4}, Lm7;->a(Ljava/lang/Throwable;Ljava/lang/Throwable;)V

    .line 69
    .line 70
    .line 71
    goto :goto_1

    .line 72
    :cond_3
    return-void
.end method

.method public static s(Li3;)Lp;
    .registers 2

    .line 1
    :goto_0
    invoke-virtual {p0}, Li3;->k()Z

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    if-eqz v0, :cond_0

    .line 6
    .line 7
    invoke-virtual {p0}, Li3;->j()Li3;

    .line 8
    .line 9
    .line 10
    move-result-object p0

    .line 11
    goto :goto_0

    .line 12
    :cond_0
    invoke-virtual {p0}, Li3;->i()Li3;

    .line 13
    .line 14
    .line 15
    move-result-object p0

    .line 16
    invoke-virtual {p0}, Li3;->k()Z

    .line 17
    .line 18
    .line 19
    move-result v0

    .line 20
    if-nez v0, :cond_0

    .line 21
    .line 22
    instance-of v0, p0, Lp;

    .line 23
    .line 24
    if-eqz v0, :cond_1

    .line 25
    .line 26
    check-cast p0, Lp;

    .line 27
    .line 28
    return-object p0

    .line 29
    :cond_1
    instance-of v0, p0, Lc4;

    .line 30
    .line 31
    if-eqz v0, :cond_0

    .line 32
    .line 33
    const/4 p0, 0x0

    .line 34
    return-object p0
.end method

.method public static x(Ljava/lang/Object;)Ljava/lang/String;
    .registers 2

    .line 1
    instance-of v0, p0, Lx2;

    .line 2
    .line 3
    if-eqz v0, :cond_1

    .line 4
    .line 5
    check-cast p0, Lx2;

    .line 6
    .line 7
    invoke-virtual {p0}, Lx2;->e()Z

    .line 8
    .line 9
    .line 10
    move-result v0

    .line 11
    if-eqz v0, :cond_0

    .line 12
    .line 13
    const-string p0, "Cancelling"

    .line 14
    .line 15
    return-object p0

    .line 16
    :cond_0
    invoke-virtual {p0}, Lx2;->f()Z

    .line 17
    .line 18
    .line 19
    move-result p0

    .line 20
    if-eqz p0, :cond_2

    .line 21
    .line 22
    const-string p0, "Completing"

    .line 23
    .line 24
    return-object p0

    .line 25
    :cond_1
    instance-of v0, p0, Lf2;

    .line 26
    .line 27
    if-eqz v0, :cond_4

    .line 28
    .line 29
    check-cast p0, Lf2;

    .line 30
    .line 31
    invoke-interface {p0}, Lf2;->d()Z

    .line 32
    .line 33
    .line 34
    move-result p0

    .line 35
    if-eqz p0, :cond_3

    .line 36
    .line 37
    :cond_2
    const-string p0, "Active"

    .line 38
    .line 39
    return-object p0

    .line 40
    :cond_3
    const-string p0, "New"

    .line 41
    .line 42
    return-object p0

    .line 43
    :cond_4
    instance-of p0, p0, Lb0;

    .line 44
    .line 45
    if-eqz p0, :cond_5

    .line 46
    .line 47
    const-string p0, "Cancelled"

    .line 48
    .line 49
    return-object p0

    .line 50
    :cond_5
    const-string p0, "Completed"

    .line 51
    .line 52
    return-object p0
.end method


# virtual methods
.method public final a(Ld1;)Lf1;
    .registers 2

    .line 1
    invoke-static {p0, p1}, Lk7;->c(Lf1;Ld1;)Lf1;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public final b(Ld1;)Lg1;
    .registers 2

    .line 1
    invoke-static {p0, p1}, Lk7;->d(Lf1;Ld1;)Lg1;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public final e(Ljava/lang/Object;Lu1;)Ljava/lang/Object;
    .registers 3

    .line 1
    invoke-interface {p2, p1, p0}, Lu1;->f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method

.method public final f(Ly2;)Lo;
    .registers 8

    .line 1
    new-instance v5, Lp;

    .line 2
    .line 3
    invoke-direct {v5, p1}, Lp;-><init>(Ly2;)V

    .line 4
    .line 5
    .line 6
    iput-object p0, v5, Lu2;->d:Ly2;

    .line 7
    .line 8
    :goto_0
    invoke-virtual {p0}, Ly2;->p()Ljava/lang/Object;

    .line 9
    .line 10
    .line 11
    move-result-object v4

    .line 12
    instance-of p1, v4, Ll1;

    .line 13
    .line 14
    if-eqz p1, :cond_1

    .line 15
    .line 16
    move-object p1, v4

    .line 17
    check-cast p1, Ll1;

    .line 18
    .line 19
    iget-boolean v0, p1, Ll1;->a:Z

    .line 20
    .line 21
    if-eqz v0, :cond_0

    .line 22
    .line 23
    :goto_1
    sget-object v0, Lj;->a:Lsun/misc/Unsafe;

    .line 24
    .line 25
    sget-wide v2, Ly2;->b:J

    .line 26
    .line 27
    move-object v1, p0

    .line 28
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 29
    .line 30
    .line 31
    move-result p0

    .line 32
    if-nez p0, :cond_4

    .line 33
    .line 34
    invoke-virtual {v0, v1, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 35
    .line 36
    .line 37
    move-result-object p0

    .line 38
    if-ne p0, v4, :cond_2

    .line 39
    .line 40
    move-object p0, v1

    .line 41
    goto :goto_1

    .line 42
    :cond_0
    move-object v1, p0

    .line 43
    invoke-virtual {v1, p1}, Ly2;->v(Ll1;)V

    .line 44
    .line 45
    .line 46
    goto :goto_2

    .line 47
    :cond_1
    move-object v1, p0

    .line 48
    instance-of p0, v4, Lf2;

    .line 49
    .line 50
    sget-object p1, Le4;->a:Le4;

    .line 51
    .line 52
    const/4 v0, 0x0

    .line 53
    if-eqz p0, :cond_a

    .line 54
    .line 55
    move-object p0, v4

    .line 56
    check-cast p0, Lf2;

    .line 57
    .line 58
    invoke-interface {p0}, Lf2;->c()Lc4;

    .line 59
    .line 60
    .line 61
    move-result-object p0

    .line 62
    if-nez p0, :cond_3

    .line 63
    .line 64
    check-cast v4, Lu2;

    .line 65
    .line 66
    invoke-virtual {v1, v4}, Ly2;->w(Lu2;)V

    .line 67
    .line 68
    .line 69
    :cond_2
    :goto_2
    move-object p0, v1

    .line 70
    goto :goto_0

    .line 71
    :cond_3
    const/4 v2, 0x7

    .line 72
    invoke-virtual {p0, v5, v2}, Li3;->e(Li3;I)Z

    .line 73
    .line 74
    .line 75
    move-result v2

    .line 76
    if-eqz v2, :cond_5

    .line 77
    .line 78
    :cond_4
    return-object v5

    .line 79
    :cond_5
    const/4 v2, 0x3

    .line 80
    invoke-virtual {p0, v5, v2}, Li3;->e(Li3;I)Z

    .line 81
    .line 82
    .line 83
    move-result p0

    .line 84
    invoke-virtual {v1}, Ly2;->p()Ljava/lang/Object;

    .line 85
    .line 86
    .line 87
    move-result-object v1

    .line 88
    instance-of v2, v1, Lx2;

    .line 89
    .line 90
    if-eqz v2, :cond_6

    .line 91
    .line 92
    check-cast v1, Lx2;

    .line 93
    .line 94
    invoke-virtual {v1}, Lx2;->b()Ljava/lang/Throwable;

    .line 95
    .line 96
    .line 97
    move-result-object v0

    .line 98
    goto :goto_4

    .line 99
    :cond_6
    sget-boolean v2, Li1;->a:Z

    .line 100
    .line 101
    instance-of v2, v1, Lb0;

    .line 102
    .line 103
    if-eqz v2, :cond_7

    .line 104
    .line 105
    check-cast v1, Lb0;

    .line 106
    .line 107
    goto :goto_3

    .line 108
    :cond_7
    move-object v1, v0

    .line 109
    :goto_3
    if-eqz v1, :cond_8

    .line 110
    .line 111
    iget-object v0, v1, Lb0;->a:Ljava/lang/Throwable;

    .line 112
    .line 113
    :cond_8
    :goto_4
    invoke-virtual {v5, v0}, Lp;->n(Ljava/lang/Throwable;)V

    .line 114
    .line 115
    .line 116
    if-eqz p0, :cond_9

    .line 117
    .line 118
    sget-boolean p0, Li1;->a:Z

    .line 119
    .line 120
    return-object v5

    .line 121
    :cond_9
    return-object p1

    .line 122
    :cond_a
    invoke-virtual {v1}, Ly2;->p()Ljava/lang/Object;

    .line 123
    .line 124
    .line 125
    move-result-object p0

    .line 126
    instance-of v1, p0, Lb0;

    .line 127
    .line 128
    if-eqz v1, :cond_b

    .line 129
    .line 130
    check-cast p0, Lb0;

    .line 131
    .line 132
    goto :goto_5

    .line 133
    :cond_b
    move-object p0, v0

    .line 134
    :goto_5
    if-eqz p0, :cond_c

    .line 135
    .line 136
    iget-object v0, p0, Lb0;->a:Ljava/lang/Throwable;

    .line 137
    .line 138
    :cond_c
    invoke-virtual {v5, v0}, Lp;->n(Ljava/lang/Throwable;)V

    .line 139
    .line 140
    .line 141
    return-object p1
.end method

.method public final getKey()Ld1;
    .registers 1

    .line 1
    sget-object p0, Ld1;->d:Ld1;

    .line 2
    .line 3
    return-object p0
.end method

.method public final h()V
    .registers 1

    .line 1
    return-void
.end method

.method public final i(Ljava/lang/Object;)Z
    .registers 14

    .line 1
    sget-object v0, Lf;->b:Lb6;

    .line 2
    .line 3
    instance-of v1, p0, Lt2;

    .line 4
    .line 5
    const/4 v2, 0x1

    .line 6
    if-eqz v1, :cond_3

    .line 7
    .line 8
    :cond_0
    invoke-virtual {p0}, Ly2;->p()Ljava/lang/Object;

    .line 9
    .line 10
    .line 11
    move-result-object v0

    .line 12
    instance-of v1, v0, Lf2;

    .line 13
    .line 14
    if-eqz v1, :cond_2

    .line 15
    .line 16
    instance-of v1, v0, Lx2;

    .line 17
    .line 18
    if-eqz v1, :cond_1

    .line 19
    .line 20
    move-object v1, v0

    .line 21
    check-cast v1, Lx2;

    .line 22
    .line 23
    invoke-virtual {v1}, Lx2;->f()Z

    .line 24
    .line 25
    .line 26
    move-result v1

    .line 27
    if-nez v1, :cond_2

    .line 28
    .line 29
    :cond_1
    new-instance v1, Lb0;

    .line 30
    .line 31
    invoke-virtual {p0, p1}, Ly2;->l(Ljava/lang/Object;)Ljava/lang/Throwable;

    .line 32
    .line 33
    .line 34
    move-result-object v3

    .line 35
    invoke-direct {v1, v3}, Lb0;-><init>(Ljava/lang/Throwable;)V

    .line 36
    .line 37
    .line 38
    invoke-virtual {p0, v0, v1}, Ly2;->y(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 39
    .line 40
    .line 41
    move-result-object v0

    .line 42
    sget-object v1, Lf;->d:Lb6;

    .line 43
    .line 44
    if-eq v0, v1, :cond_0

    .line 45
    .line 46
    goto :goto_0

    .line 47
    :cond_2
    sget-object v0, Lf;->b:Lb6;

    .line 48
    .line 49
    :goto_0
    sget-object v1, Lf;->c:Lb6;

    .line 50
    .line 51
    if-eq v0, v1, :cond_13

    .line 52
    .line 53
    :cond_3
    sget-object v1, Lf;->b:Lb6;

    .line 54
    .line 55
    const/4 v3, 0x0

    .line 56
    if-ne v0, v1, :cond_12

    .line 57
    .line 58
    const/4 v0, 0x0

    .line 59
    move-object v1, v0

    .line 60
    :goto_1
    invoke-virtual {p0}, Ly2;->p()Ljava/lang/Object;

    .line 61
    .line 62
    .line 63
    move-result-object v4

    .line 64
    instance-of v5, v4, Lx2;

    .line 65
    .line 66
    if-eqz v5, :cond_a

    .line 67
    .line 68
    monitor-enter v4

    .line 69
    :try_start_0
    move-object v5, v4

    .line 70
    check-cast v5, Lx2;

    .line 71
    .line 72
    sget-object v6, Lj;->a:Lsun/misc/Unsafe;

    .line 73
    .line 74
    sget-wide v7, Lx2;->b:J

    .line 75
    .line 76
    invoke-virtual {v6, v5, v7, v8}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 77
    .line 78
    .line 79
    move-result-object v5

    .line 80
    sget-object v6, Lf;->f:Lb6;

    .line 81
    .line 82
    if-ne v5, v6, :cond_4

    .line 83
    .line 84
    move v5, v2

    .line 85
    goto :goto_2

    .line 86
    :cond_4
    move v5, v3

    .line 87
    :goto_2
    if-eqz v5, :cond_6

    .line 88
    .line 89
    sget-object p0, Lf;->e:Lb6;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 90
    .line 91
    monitor-exit v4

    .line 92
    :cond_5
    :goto_3
    move-object v0, p0

    .line 93
    goto/16 :goto_6

    .line 94
    .line 95
    :cond_6
    :try_start_1
    move-object v5, v4

    .line 96
    check-cast v5, Lx2;

    .line 97
    .line 98
    invoke-virtual {v5}, Lx2;->e()Z

    .line 99
    .line 100
    .line 101
    move-result v5

    .line 102
    if-nez v1, :cond_7

    .line 103
    .line 104
    invoke-virtual {p0, p1}, Ly2;->l(Ljava/lang/Object;)Ljava/lang/Throwable;

    .line 105
    .line 106
    .line 107
    move-result-object v1

    .line 108
    :cond_7
    move-object p1, v4

    .line 109
    check-cast p1, Lx2;

    .line 110
    .line 111
    invoke-virtual {p1, v1}, Lx2;->a(Ljava/lang/Throwable;)V

    .line 112
    .line 113
    .line 114
    move-object p1, v4

    .line 115
    check-cast p1, Lx2;

    .line 116
    .line 117
    invoke-virtual {p1}, Lx2;->b()Ljava/lang/Throwable;

    .line 118
    .line 119
    .line 120
    move-result-object p1
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 121
    if-nez v5, :cond_8

    .line 122
    .line 123
    move-object v0, p1

    .line 124
    :cond_8
    monitor-exit v4

    .line 125
    if-eqz v0, :cond_9

    .line 126
    .line 127
    check-cast v4, Lx2;

    .line 128
    .line 129
    iget-object p1, v4, Lx2;->a:Lc4;

    .line 130
    .line 131
    invoke-virtual {p0, p1, v0}, Ly2;->t(Lc4;Ljava/lang/Throwable;)V

    .line 132
    .line 133
    .line 134
    :cond_9
    sget-object p0, Lf;->b:Lb6;

    .line 135
    .line 136
    goto :goto_3

    .line 137
    :catchall_0
    move-exception v0

    .line 138
    move-object p0, v0

    .line 139
    monitor-exit v4

    .line 140
    throw p0

    .line 141
    :cond_a
    instance-of v5, v4, Lf2;

    .line 142
    .line 143
    if-eqz v5, :cond_11

    .line 144
    .line 145
    if-nez v1, :cond_b

    .line 146
    .line 147
    invoke-virtual {p0, p1}, Ly2;->l(Ljava/lang/Object;)Ljava/lang/Throwable;

    .line 148
    .line 149
    .line 150
    move-result-object v1

    .line 151
    :cond_b
    move-object v9, v4

    .line 152
    check-cast v9, Lf2;

    .line 153
    .line 154
    invoke-interface {v9}, Lf2;->d()Z

    .line 155
    .line 156
    .line 157
    move-result v5

    .line 158
    if-eqz v5, :cond_e

    .line 159
    .line 160
    sget-boolean v4, Li1;->a:Z

    .line 161
    .line 162
    invoke-virtual {p0, v9}, Ly2;->o(Lf2;)Lc4;

    .line 163
    .line 164
    .line 165
    move-result-object v11

    .line 166
    if-nez v11, :cond_c

    .line 167
    .line 168
    move-object v6, p0

    .line 169
    goto :goto_5

    .line 170
    :cond_c
    new-instance v10, Lx2;

    .line 171
    .line 172
    invoke-direct {v10, v11, v1}, Lx2;-><init>(Lc4;Ljava/lang/Throwable;)V

    .line 173
    .line 174
    .line 175
    :goto_4
    sget-object v5, Lj;->a:Lsun/misc/Unsafe;

    .line 176
    .line 177
    sget-wide v7, Ly2;->b:J

    .line 178
    .line 179
    move-object v6, p0

    .line 180
    invoke-virtual/range {v5 .. v10}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 181
    .line 182
    .line 183
    move-result p0

    .line 184
    if-eqz p0, :cond_d

    .line 185
    .line 186
    invoke-virtual {v6, v11, v1}, Ly2;->t(Lc4;Ljava/lang/Throwable;)V

    .line 187
    .line 188
    .line 189
    sget-object p0, Lf;->b:Lb6;

    .line 190
    .line 191
    goto :goto_3

    .line 192
    :cond_d
    invoke-virtual {v5, v6, v7, v8}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 193
    .line 194
    .line 195
    move-result-object p0

    .line 196
    if-ne p0, v9, :cond_f

    .line 197
    .line 198
    move-object p0, v6

    .line 199
    goto :goto_4

    .line 200
    :cond_e
    move-object v6, p0

    .line 201
    new-instance p0, Lb0;

    .line 202
    .line 203
    invoke-direct {p0, v1}, Lb0;-><init>(Ljava/lang/Throwable;)V

    .line 204
    .line 205
    .line 206
    invoke-virtual {v6, v4, p0}, Ly2;->y(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 207
    .line 208
    .line 209
    move-result-object p0

    .line 210
    sget-object v5, Lf;->b:Lb6;

    .line 211
    .line 212
    if-eq p0, v5, :cond_10

    .line 213
    .line 214
    sget-object v4, Lf;->d:Lb6;

    .line 215
    .line 216
    if-ne p0, v4, :cond_5

    .line 217
    .line 218
    :cond_f
    :goto_5
    move-object p0, v6

    .line 219
    goto/16 :goto_1

    .line 220
    .line 221
    :cond_10
    const-string p0, "Cannot happen in "

    .line 222
    .line 223
    invoke-static {v4, p0}, Lv2;->a(Ljava/lang/Object;Ljava/lang/String;)V

    .line 224
    .line 225
    .line 226
    return v3

    .line 227
    :cond_11
    sget-object p0, Lf;->e:Lb6;

    .line 228
    .line 229
    goto/16 :goto_3

    .line 230
    .line 231
    :cond_12
    :goto_6
    sget-object p0, Lf;->b:Lb6;

    .line 232
    .line 233
    if-eq v0, p0, :cond_13

    .line 234
    .line 235
    sget-object p0, Lf;->c:Lb6;

    .line 236
    .line 237
    if-ne v0, p0, :cond_14

    .line 238
    .line 239
    :cond_13
    return v2

    .line 240
    :cond_14
    sget-object p0, Lf;->e:Lb6;

    .line 241
    .line 242
    if-ne v0, p0, :cond_15

    .line 243
    .line 244
    return v3

    .line 245
    :cond_15
    return v2
.end method

.method public final j(Ljava/lang/Throwable;)Z
    .registers 7

    .line 1
    instance-of v0, p0, Ll;

    .line 2
    .line 3
    const/4 v1, 0x1

    .line 4
    if-eqz v0, :cond_0

    .line 5
    .line 6
    return v1

    .line 7
    :cond_0
    instance-of v0, p1, Ljava/util/concurrent/CancellationException;

    .line 8
    .line 9
    sget-object v2, Lj;->a:Lsun/misc/Unsafe;

    .line 10
    .line 11
    sget-wide v3, Ly2;->a:J

    .line 12
    .line 13
    invoke-virtual {v2, p0, v3, v4}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    check-cast p0, Lo;

    .line 18
    .line 19
    if-eqz p0, :cond_2

    .line 20
    .line 21
    sget-object v2, Le4;->a:Le4;

    .line 22
    .line 23
    if-eq p0, v2, :cond_2

    .line 24
    .line 25
    invoke-interface {p0, p1}, Lo;->b(Ljava/lang/Throwable;)Z

    .line 26
    .line 27
    .line 28
    move-result p0

    .line 29
    if-nez p0, :cond_1

    .line 30
    .line 31
    if-nez v0, :cond_1

    .line 32
    .line 33
    const/4 p0, 0x0

    .line 34
    return p0

    .line 35
    :cond_1
    return v1

    .line 36
    :cond_2
    return v0
.end method

.method public final k(Lf2;Ljava/lang/Object;)V
    .registers 9

    .line 1
    sget-object v0, Lj;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Ly2;->a:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object v3

    .line 9
    check-cast v3, Lo;

    .line 10
    .line 11
    if-eqz v3, :cond_0

    .line 12
    .line 13
    invoke-interface {v3}, Lk1;->a()V

    .line 14
    .line 15
    .line 16
    sget-object v3, Le4;->a:Le4;

    .line 17
    .line 18
    invoke-virtual {v0, p0, v1, v2, v3}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 19
    .line 20
    .line 21
    :cond_0
    instance-of v0, p2, Lb0;

    .line 22
    .line 23
    const/4 v1, 0x0

    .line 24
    if-eqz v0, :cond_1

    .line 25
    .line 26
    check-cast p2, Lb0;

    .line 27
    .line 28
    goto :goto_0

    .line 29
    :cond_1
    move-object p2, v1

    .line 30
    :goto_0
    if-eqz p2, :cond_2

    .line 31
    .line 32
    iget-object p2, p2, Lb0;->a:Ljava/lang/Throwable;

    .line 33
    .line 34
    goto :goto_1

    .line 35
    :cond_2
    move-object p2, v1

    .line 36
    :goto_1
    instance-of v0, p1, Lu2;

    .line 37
    .line 38
    const-string v2, " for "

    .line 39
    .line 40
    const-string v3, "Exception in completion handler "

    .line 41
    .line 42
    if-eqz v0, :cond_3

    .line 43
    .line 44
    :try_start_0
    move-object v0, p1

    .line 45
    check-cast v0, Lu2;

    .line 46
    .line 47
    invoke-virtual {v0, p2}, Lu2;->n(Ljava/lang/Throwable;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 48
    .line 49
    .line 50
    return-void

    .line 51
    :catchall_0
    move-exception p2

    .line 52
    new-instance v0, Lc0;

    .line 53
    .line 54
    new-instance v1, Ljava/lang/StringBuilder;

    .line 55
    .line 56
    invoke-direct {v1, v3}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 57
    .line 58
    .line 59
    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 60
    .line 61
    .line 62
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 63
    .line 64
    .line 65
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 66
    .line 67
    .line 68
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 69
    .line 70
    .line 71
    move-result-object p1

    .line 72
    invoke-direct {v0, p1, p2}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .line 73
    .line 74
    .line 75
    invoke-virtual {p0, v0}, Ly2;->q(Lc0;)V

    .line 76
    .line 77
    .line 78
    goto :goto_4

    .line 79
    :cond_3
    invoke-interface {p1}, Lf2;->c()Lc4;

    .line 80
    .line 81
    .line 82
    move-result-object p1

    .line 83
    if-eqz p1, :cond_7

    .line 84
    .line 85
    new-instance v0, Lg3;

    .line 86
    .line 87
    const/4 v4, 0x1

    .line 88
    invoke-direct {v0, v4}, Lg3;-><init>(I)V

    .line 89
    .line 90
    .line 91
    invoke-virtual {p1, v0, v4}, Li3;->e(Li3;I)Z

    .line 92
    .line 93
    .line 94
    invoke-virtual {p1}, Li3;->h()Ljava/lang/Object;

    .line 95
    .line 96
    .line 97
    move-result-object v0

    .line 98
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 99
    .line 100
    .line 101
    check-cast v0, Li3;

    .line 102
    .line 103
    :goto_2
    invoke-virtual {v0, p1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 104
    .line 105
    .line 106
    move-result v4

    .line 107
    if-nez v4, :cond_6

    .line 108
    .line 109
    instance-of v4, v0, Lu2;

    .line 110
    .line 111
    if-eqz v4, :cond_5

    .line 112
    .line 113
    :try_start_1
    move-object v4, v0

    .line 114
    check-cast v4, Lu2;

    .line 115
    .line 116
    invoke-virtual {v4, p2}, Lu2;->n(Ljava/lang/Throwable;)V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_1

    .line 117
    .line 118
    .line 119
    goto :goto_3

    .line 120
    :catchall_1
    move-exception v4

    .line 121
    if-eqz v1, :cond_4

    .line 122
    .line 123
    invoke-static {v1, v4}, Lm7;->a(Ljava/lang/Throwable;Ljava/lang/Throwable;)V

    .line 124
    .line 125
    .line 126
    goto :goto_3

    .line 127
    :cond_4
    new-instance v1, Lc0;

    .line 128
    .line 129
    new-instance v5, Ljava/lang/StringBuilder;

    .line 130
    .line 131
    invoke-direct {v5, v3}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 132
    .line 133
    .line 134
    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 135
    .line 136
    .line 137
    invoke-virtual {v5, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 138
    .line 139
    .line 140
    invoke-virtual {v5, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 141
    .line 142
    .line 143
    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 144
    .line 145
    .line 146
    move-result-object v5

    .line 147
    invoke-direct {v1, v5, v4}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .line 148
    .line 149
    .line 150
    :cond_5
    :goto_3
    invoke-virtual {v0}, Li3;->i()Li3;

    .line 151
    .line 152
    .line 153
    move-result-object v0

    .line 154
    goto :goto_2

    .line 155
    :cond_6
    if-eqz v1, :cond_7

    .line 156
    .line 157
    invoke-virtual {p0, v1}, Ly2;->q(Lc0;)V

    .line 158
    .line 159
    .line 160
    :cond_7
    :goto_4
    return-void
.end method

.method public final l(Ljava/lang/Object;)Ljava/lang/Throwable;
    .registers 5

    .line 1
    instance-of p0, p1, Ljava/lang/Throwable;

    .line 2
    .line 3
    if-eqz p0, :cond_0

    .line 4
    .line 5
    check-cast p1, Ljava/lang/Throwable;

    .line 6
    .line 7
    return-object p1

    .line 8
    :cond_0
    check-cast p1, Ly2;

    .line 9
    .line 10
    invoke-virtual {p1}, Ly2;->p()Ljava/lang/Object;

    .line 11
    .line 12
    .line 13
    move-result-object p0

    .line 14
    instance-of v0, p0, Lx2;

    .line 15
    .line 16
    const/4 v1, 0x0

    .line 17
    if-eqz v0, :cond_1

    .line 18
    .line 19
    move-object v0, p0

    .line 20
    check-cast v0, Lx2;

    .line 21
    .line 22
    invoke-virtual {v0}, Lx2;->b()Ljava/lang/Throwable;

    .line 23
    .line 24
    .line 25
    move-result-object v0

    .line 26
    goto :goto_0

    .line 27
    :cond_1
    instance-of v0, p0, Lb0;

    .line 28
    .line 29
    if-eqz v0, :cond_2

    .line 30
    .line 31
    move-object v0, p0

    .line 32
    check-cast v0, Lb0;

    .line 33
    .line 34
    iget-object v0, v0, Lb0;->a:Ljava/lang/Throwable;

    .line 35
    .line 36
    goto :goto_0

    .line 37
    :cond_2
    instance-of v0, p0, Lf2;

    .line 38
    .line 39
    if-nez v0, :cond_5

    .line 40
    .line 41
    move-object v0, v1

    .line 42
    :goto_0
    instance-of v2, v0, Ljava/util/concurrent/CancellationException;

    .line 43
    .line 44
    if-eqz v2, :cond_3

    .line 45
    .line 46
    move-object v1, v0

    .line 47
    check-cast v1, Ljava/util/concurrent/CancellationException;

    .line 48
    .line 49
    :cond_3
    if-nez v1, :cond_4

    .line 50
    .line 51
    new-instance v1, Ls2;

    .line 52
    .line 53
    invoke-static {p0}, Ly2;->x(Ljava/lang/Object;)Ljava/lang/String;

    .line 54
    .line 55
    .line 56
    move-result-object p0

    .line 57
    const-string v2, "Parent job is "

    .line 58
    .line 59
    invoke-virtual {v2, p0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;

    .line 60
    .line 61
    .line 62
    move-result-object p0

    .line 63
    invoke-direct {v1, p0, v0, p1}, Ls2;-><init>(Ljava/lang/String;Ljava/lang/Throwable;Lr2;)V

    .line 64
    .line 65
    .line 66
    :cond_4
    return-object v1

    .line 67
    :cond_5
    const-string p1, "Cannot be cancelling child in this state: "

    .line 68
    .line 69
    invoke-static {p0, p1}, Lv2;->a(Ljava/lang/Object;Ljava/lang/String;)V

    .line 70
    .line 71
    .line 72
    return-object v1
.end method

.method public final m(Lx2;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 11

    .line 1
    sget-boolean v0, Li1;->a:Z

    .line 2
    .line 3
    instance-of v0, p2, Lb0;

    .line 4
    .line 5
    const/4 v1, 0x0

    .line 6
    if-eqz v0, :cond_0

    .line 7
    .line 8
    move-object v0, p2

    .line 9
    check-cast v0, Lb0;

    .line 10
    .line 11
    goto :goto_0

    .line 12
    :cond_0
    move-object v0, v1

    .line 13
    :goto_0
    if-eqz v0, :cond_1

    .line 14
    .line 15
    iget-object v0, v0, Lb0;->a:Ljava/lang/Throwable;

    .line 16
    .line 17
    goto :goto_1

    .line 18
    :cond_1
    move-object v0, v1

    .line 19
    :goto_1
    monitor-enter p1

    .line 20
    :try_start_0
    invoke-virtual {p1}, Lx2;->e()Z

    .line 21
    .line 22
    .line 23
    invoke-virtual {p1, v0}, Lx2;->g(Ljava/lang/Throwable;)Ljava/util/ArrayList;

    .line 24
    .line 25
    .line 26
    move-result-object v2

    .line 27
    invoke-interface {v2}, Ljava/util/List;->isEmpty()Z

    .line 28
    .line 29
    .line 30
    move-result v3
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 31
    if-eqz v3, :cond_2

    .line 32
    .line 33
    :try_start_1
    invoke-virtual {p1}, Lx2;->e()Z

    .line 34
    .line 35
    .line 36
    move-result v3

    .line 37
    if-eqz v3, :cond_5

    .line 38
    .line 39
    new-instance v3, Ls2;

    .line 40
    .line 41
    const-string v4, "Job was cancelled"

    .line 42
    .line 43
    invoke-direct {v3, v4, v1, p0}, Ls2;-><init>(Ljava/lang/String;Ljava/lang/Throwable;Lr2;)V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 44
    .line 45
    .line 46
    move-object v1, v3

    .line 47
    goto :goto_2

    .line 48
    :cond_2
    :try_start_2
    invoke-virtual {v2}, Ljava/util/ArrayList;->size()I

    .line 49
    .line 50
    .line 51
    move-result v3
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    .line 52
    const/4 v4, 0x0

    .line 53
    move v5, v4

    .line 54
    :cond_3
    if-ge v5, v3, :cond_4

    .line 55
    .line 56
    :try_start_3
    invoke-virtual {v2, v5}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 57
    .line 58
    .line 59
    move-result-object v6

    .line 60
    add-int/lit8 v5, v5, 0x1

    .line 61
    .line 62
    move-object v7, v6

    .line 63
    check-cast v7, Ljava/lang/Throwable;

    .line 64
    .line 65
    instance-of v7, v7, Ljava/util/concurrent/CancellationException;
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_0

    .line 66
    .line 67
    if-nez v7, :cond_3

    .line 68
    .line 69
    move-object v1, v6

    .line 70
    :cond_4
    :try_start_4
    check-cast v1, Ljava/lang/Throwable;

    .line 71
    .line 72
    if-nez v1, :cond_5

    .line 73
    .line 74
    invoke-interface {v2, v4}, Ljava/util/List;->get(I)Ljava/lang/Object;

    .line 75
    .line 76
    .line 77
    move-result-object v1

    .line 78
    check-cast v1, Ljava/lang/Throwable;
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_1

    .line 79
    .line 80
    :cond_5
    :goto_2
    if-eqz v1, :cond_6

    .line 81
    .line 82
    :try_start_5
    invoke-static {v1, v2}, Ly2;->g(Ljava/lang/Throwable;Ljava/util/ArrayList;)V
    :try_end_5
    .catchall {:try_start_5 .. :try_end_5} :catchall_0

    .line 83
    .line 84
    .line 85
    goto :goto_3

    .line 86
    :catchall_0
    move-exception v0

    .line 87
    move-object p0, v0

    .line 88
    move-object v6, p1

    .line 89
    goto :goto_5

    .line 90
    :cond_6
    :goto_3
    monitor-exit p1

    .line 91
    if-eqz v1, :cond_7

    .line 92
    .line 93
    if-eq v1, v0, :cond_7

    .line 94
    .line 95
    new-instance p2, Lb0;

    .line 96
    .line 97
    invoke-direct {p2, v1}, Lb0;-><init>(Ljava/lang/Throwable;)V

    .line 98
    .line 99
    .line 100
    :cond_7
    if-eqz v1, :cond_8

    .line 101
    .line 102
    invoke-virtual {p0, v1}, Ly2;->j(Ljava/lang/Throwable;)Z

    .line 103
    .line 104
    .line 105
    move-result v0

    .line 106
    if-eqz v0, :cond_8

    .line 107
    .line 108
    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 109
    .line 110
    .line 111
    move-object v2, p2

    .line 112
    check-cast v2, Lb0;

    .line 113
    .line 114
    sget-object v1, Lj;->a:Lsun/misc/Unsafe;

    .line 115
    .line 116
    sget-wide v3, Lb0;->b:J

    .line 117
    .line 118
    const/4 v5, 0x0

    .line 119
    const/4 v6, 0x1

    .line 120
    invoke-virtual/range {v1 .. v6}, Lsun/misc/Unsafe;->compareAndSwapInt(Ljava/lang/Object;JII)Z

    .line 121
    .line 122
    .line 123
    :cond_8
    instance-of v0, p2, Lf2;

    .line 124
    .line 125
    if-eqz v0, :cond_9

    .line 126
    .line 127
    new-instance v0, Ld1;

    .line 128
    .line 129
    move-object v1, p2

    .line 130
    check-cast v1, Lf2;

    .line 131
    .line 132
    invoke-direct {v0, v1}, Ld1;-><init>(Lf2;)V

    .line 133
    .line 134
    .line 135
    move-object v7, v0

    .line 136
    goto :goto_4

    .line 137
    :cond_9
    move-object v7, p2

    .line 138
    :goto_4
    sget-object v2, Lj;->a:Lsun/misc/Unsafe;

    .line 139
    .line 140
    sget-wide v4, Ly2;->b:J

    .line 141
    .line 142
    move-object v3, p0

    .line 143
    move-object v6, p1

    .line 144
    invoke-virtual/range {v2 .. v7}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 145
    .line 146
    .line 147
    move-result p0

    .line 148
    if-nez p0, :cond_a

    .line 149
    .line 150
    invoke-virtual {v2, v3, v4, v5}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 151
    .line 152
    .line 153
    move-result-object p0

    .line 154
    if-eq p0, v6, :cond_b

    .line 155
    .line 156
    :cond_a
    sget-boolean p0, Li1;->a:Z

    .line 157
    .line 158
    invoke-virtual {v3, v6, p2}, Ly2;->k(Lf2;Ljava/lang/Object;)V

    .line 159
    .line 160
    .line 161
    return-object p2

    .line 162
    :cond_b
    move-object p0, v3

    .line 163
    move-object p1, v6

    .line 164
    goto :goto_4

    .line 165
    :catchall_1
    move-exception v0

    .line 166
    move-object v6, p1

    .line 167
    move-object p0, v0

    .line 168
    :goto_5
    monitor-exit v6

    .line 169
    throw p0
.end method

.method public abstract n()Z
.end method

.method public final o(Lf2;)Lc4;
    .registers 4

    .line 1
    invoke-interface {p1}, Lf2;->c()Lc4;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    if-nez v0, :cond_2

    .line 6
    .line 7
    instance-of v0, p1, Ll1;

    .line 8
    .line 9
    if-eqz v0, :cond_0

    .line 10
    .line 11
    new-instance p0, Lc4;

    .line 12
    .line 13
    invoke-direct {p0}, Li3;-><init>()V

    .line 14
    .line 15
    .line 16
    return-object p0

    .line 17
    :cond_0
    instance-of v0, p1, Lu2;

    .line 18
    .line 19
    const/4 v1, 0x0

    .line 20
    if-eqz v0, :cond_1

    .line 21
    .line 22
    check-cast p1, Lu2;

    .line 23
    .line 24
    invoke-virtual {p0, p1}, Ly2;->w(Lu2;)V

    .line 25
    .line 26
    .line 27
    return-object v1

    .line 28
    :cond_1
    const-string p0, "State should have list: "

    .line 29
    .line 30
    invoke-static {p1, p0}, Lv2;->a(Ljava/lang/Object;Ljava/lang/String;)V

    .line 31
    .line 32
    .line 33
    return-object v1

    .line 34
    :cond_2
    return-object v0
.end method

.method public final p()Ljava/lang/Object;
    .registers 4

    .line 1
    sget-object v0, Lj;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    sget-wide v1, Ly2;->b:J

    .line 4
    .line 5
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    return-object p0
.end method

.method public final q(Lc0;)V
    .registers 2

    .line 1
    throw p1
.end method

.method public final r(ZLu2;)Lk1;
    .registers 9

    .line 1
    iput-object p0, p2, Lu2;->d:Ly2;

    .line 2
    .line 3
    :goto_0
    invoke-virtual {p0}, Ly2;->p()Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object v4

    .line 7
    instance-of v0, v4, Ll1;

    .line 8
    .line 9
    if-eqz v0, :cond_1

    .line 10
    .line 11
    move-object v0, v4

    .line 12
    check-cast v0, Ll1;

    .line 13
    .line 14
    iget-boolean v1, v0, Ll1;->a:Z

    .line 15
    .line 16
    if-eqz v1, :cond_0

    .line 17
    .line 18
    :goto_1
    sget-object v0, Lj;->a:Lsun/misc/Unsafe;

    .line 19
    .line 20
    sget-wide v2, Ly2;->b:J

    .line 21
    .line 22
    move-object v1, p0

    .line 23
    move-object v5, p2

    .line 24
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 25
    .line 26
    .line 27
    move-result p0

    .line 28
    if-nez p0, :cond_7

    .line 29
    .line 30
    invoke-virtual {v0, v1, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 31
    .line 32
    .line 33
    move-result-object p0

    .line 34
    if-ne p0, v4, :cond_8

    .line 35
    .line 36
    move-object p0, v1

    .line 37
    move-object p2, v5

    .line 38
    goto :goto_1

    .line 39
    :cond_0
    move-object v1, p0

    .line 40
    move-object v5, p2

    .line 41
    invoke-virtual {v1, v0}, Ly2;->v(Ll1;)V

    .line 42
    .line 43
    .line 44
    goto :goto_4

    .line 45
    :cond_1
    move-object v1, p0

    .line 46
    move-object v5, p2

    .line 47
    instance-of p0, v4, Lf2;

    .line 48
    .line 49
    sget-object p2, Le4;->a:Le4;

    .line 50
    .line 51
    const/4 v0, 0x0

    .line 52
    if-eqz p0, :cond_9

    .line 53
    .line 54
    move-object p0, v4

    .line 55
    check-cast p0, Lf2;

    .line 56
    .line 57
    invoke-interface {p0}, Lf2;->c()Lc4;

    .line 58
    .line 59
    .line 60
    move-result-object v2

    .line 61
    if-nez v2, :cond_2

    .line 62
    .line 63
    check-cast v4, Lu2;

    .line 64
    .line 65
    invoke-virtual {v1, v4}, Ly2;->w(Lu2;)V

    .line 66
    .line 67
    .line 68
    goto :goto_4

    .line 69
    :cond_2
    invoke-virtual {v5}, Lu2;->m()Z

    .line 70
    .line 71
    .line 72
    move-result v3

    .line 73
    if-eqz v3, :cond_6

    .line 74
    .line 75
    instance-of v3, p0, Lx2;

    .line 76
    .line 77
    if-eqz v3, :cond_3

    .line 78
    .line 79
    check-cast p0, Lx2;

    .line 80
    .line 81
    goto :goto_2

    .line 82
    :cond_3
    move-object p0, v0

    .line 83
    :goto_2
    if-eqz p0, :cond_4

    .line 84
    .line 85
    invoke-virtual {p0}, Lx2;->b()Ljava/lang/Throwable;

    .line 86
    .line 87
    .line 88
    move-result-object v0

    .line 89
    :cond_4
    if-nez v0, :cond_5

    .line 90
    .line 91
    const/4 p0, 0x5

    .line 92
    invoke-virtual {v2, v5, p0}, Li3;->e(Li3;I)Z

    .line 93
    .line 94
    .line 95
    move-result p0

    .line 96
    goto :goto_3

    .line 97
    :cond_5
    if-eqz p1, :cond_c

    .line 98
    .line 99
    invoke-virtual {v5, v0}, Lu2;->n(Ljava/lang/Throwable;)V

    .line 100
    .line 101
    .line 102
    return-object p2

    .line 103
    :cond_6
    const/4 p0, 0x1

    .line 104
    invoke-virtual {v2, v5, p0}, Li3;->e(Li3;I)Z

    .line 105
    .line 106
    .line 107
    move-result p0

    .line 108
    :goto_3
    if-eqz p0, :cond_8

    .line 109
    .line 110
    :cond_7
    return-object v5

    .line 111
    :cond_8
    :goto_4
    move-object p0, v1

    .line 112
    move-object p2, v5

    .line 113
    goto :goto_0

    .line 114
    :cond_9
    if-eqz p1, :cond_c

    .line 115
    .line 116
    invoke-virtual {v1}, Ly2;->p()Ljava/lang/Object;

    .line 117
    .line 118
    .line 119
    move-result-object p0

    .line 120
    instance-of p1, p0, Lb0;

    .line 121
    .line 122
    if-eqz p1, :cond_a

    .line 123
    .line 124
    check-cast p0, Lb0;

    .line 125
    .line 126
    goto :goto_5

    .line 127
    :cond_a
    move-object p0, v0

    .line 128
    :goto_5
    if-eqz p0, :cond_b

    .line 129
    .line 130
    iget-object v0, p0, Lb0;->a:Ljava/lang/Throwable;

    .line 131
    .line 132
    :cond_b
    invoke-virtual {v5, v0}, Lu2;->n(Ljava/lang/Throwable;)V

    .line 133
    .line 134
    .line 135
    :cond_c
    return-object p2
.end method

.method public final start()Z
    .registers 9

    .line 1
    :goto_0
    invoke-virtual {p0}, Ly2;->p()Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object v4

    .line 5
    instance-of v0, v4, Ll1;

    .line 6
    .line 7
    sget-wide v6, Ly2;->b:J

    .line 8
    .line 9
    if-eqz v0, :cond_0

    .line 10
    .line 11
    move-object v0, v4

    .line 12
    check-cast v0, Ll1;

    .line 13
    .line 14
    iget-boolean v0, v0, Ll1;->a:Z

    .line 15
    .line 16
    if-nez v0, :cond_5

    .line 17
    .line 18
    sget-object v5, Lf;->g:Ll1;

    .line 19
    .line 20
    :goto_1
    sget-object v0, Lj;->a:Lsun/misc/Unsafe;

    .line 21
    .line 22
    sget-wide v2, Ly2;->b:J

    .line 23
    .line 24
    move-object v1, p0

    .line 25
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 26
    .line 27
    .line 28
    move-result p0

    .line 29
    if-nez p0, :cond_2

    .line 30
    .line 31
    invoke-virtual {v0, v1, v6, v7}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 32
    .line 33
    .line 34
    move-result-object p0

    .line 35
    if-ne p0, v4, :cond_4

    .line 36
    .line 37
    move-object p0, v1

    .line 38
    goto :goto_1

    .line 39
    :cond_0
    move-object v1, p0

    .line 40
    instance-of p0, v4, Le2;

    .line 41
    .line 42
    if-eqz p0, :cond_5

    .line 43
    .line 44
    move-object p0, v4

    .line 45
    check-cast p0, Le2;

    .line 46
    .line 47
    iget-object v5, p0, Le2;->a:Lc4;

    .line 48
    .line 49
    :cond_1
    sget-object v0, Lj;->a:Lsun/misc/Unsafe;

    .line 50
    .line 51
    sget-wide v2, Ly2;->b:J

    .line 52
    .line 53
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 54
    .line 55
    .line 56
    move-result p0

    .line 57
    if-eqz p0, :cond_3

    .line 58
    .line 59
    :cond_2
    const/4 p0, 0x1

    .line 60
    return p0

    .line 61
    :cond_3
    invoke-virtual {v0, v1, v6, v7}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 62
    .line 63
    .line 64
    move-result-object p0

    .line 65
    if-eq p0, v4, :cond_1

    .line 66
    .line 67
    :cond_4
    move-object p0, v1

    .line 68
    goto :goto_0

    .line 69
    :cond_5
    const/4 p0, 0x0

    .line 70
    return p0
.end method

.method public final t(Lc4;Ljava/lang/Throwable;)V
    .registers 8

    .line 1
    new-instance v0, Lg3;

    .line 2
    .line 3
    const/4 v1, 0x4

    .line 4
    invoke-direct {v0, v1}, Lg3;-><init>(I)V

    .line 5
    .line 6
    .line 7
    invoke-virtual {p1, v0, v1}, Li3;->e(Li3;I)Z

    .line 8
    .line 9
    .line 10
    invoke-virtual {p1}, Li3;->h()Ljava/lang/Object;

    .line 11
    .line 12
    .line 13
    move-result-object v0

    .line 14
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 15
    .line 16
    .line 17
    check-cast v0, Li3;

    .line 18
    .line 19
    const/4 v1, 0x0

    .line 20
    :goto_0
    invoke-virtual {v0, p1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 21
    .line 22
    .line 23
    move-result v2

    .line 24
    if-nez v2, :cond_2

    .line 25
    .line 26
    instance-of v2, v0, Lu2;

    .line 27
    .line 28
    if-eqz v2, :cond_1

    .line 29
    .line 30
    move-object v2, v0

    .line 31
    check-cast v2, Lu2;

    .line 32
    .line 33
    invoke-virtual {v2}, Lu2;->m()Z

    .line 34
    .line 35
    .line 36
    move-result v2

    .line 37
    if-eqz v2, :cond_1

    .line 38
    .line 39
    :try_start_0
    move-object v2, v0

    .line 40
    check-cast v2, Lu2;

    .line 41
    .line 42
    invoke-virtual {v2, p2}, Lu2;->n(Ljava/lang/Throwable;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 43
    .line 44
    .line 45
    goto :goto_1

    .line 46
    :catchall_0
    move-exception v2

    .line 47
    if-eqz v1, :cond_0

    .line 48
    .line 49
    invoke-static {v1, v2}, Lm7;->a(Ljava/lang/Throwable;Ljava/lang/Throwable;)V

    .line 50
    .line 51
    .line 52
    goto :goto_1

    .line 53
    :cond_0
    new-instance v1, Lc0;

    .line 54
    .line 55
    new-instance v3, Ljava/lang/StringBuilder;

    .line 56
    .line 57
    const-string v4, "Exception in completion handler "

    .line 58
    .line 59
    invoke-direct {v3, v4}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 60
    .line 61
    .line 62
    invoke-virtual {v3, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 63
    .line 64
    .line 65
    const-string v4, " for "

    .line 66
    .line 67
    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 68
    .line 69
    .line 70
    invoke-virtual {v3, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 71
    .line 72
    .line 73
    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 74
    .line 75
    .line 76
    move-result-object v3

    .line 77
    invoke-direct {v1, v3, v2}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .line 78
    .line 79
    .line 80
    :cond_1
    :goto_1
    invoke-virtual {v0}, Li3;->i()Li3;

    .line 81
    .line 82
    .line 83
    move-result-object v0

    .line 84
    goto :goto_0

    .line 85
    :cond_2
    if-eqz v1, :cond_3

    .line 86
    .line 87
    invoke-virtual {p0, v1}, Ly2;->q(Lc0;)V

    .line 88
    .line 89
    .line 90
    :cond_3
    invoke-virtual {p0, p2}, Ly2;->j(Ljava/lang/Throwable;)Z

    .line 91
    .line 92
    .line 93
    return-void
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    new-instance v1, Ljava/lang/StringBuilder;

    .line 4
    .line 5
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 6
    .line 7
    .line 8
    move-result-object v2

    .line 9
    invoke-virtual {v2}, Ljava/lang/Class;->getSimpleName()Ljava/lang/String;

    .line 10
    .line 11
    .line 12
    move-result-object v2

    .line 13
    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 14
    .line 15
    .line 16
    const/16 v2, 0x7b

    .line 17
    .line 18
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 19
    .line 20
    .line 21
    invoke-virtual {p0}, Ly2;->p()Ljava/lang/Object;

    .line 22
    .line 23
    .line 24
    move-result-object v2

    .line 25
    invoke-static {v2}, Ly2;->x(Ljava/lang/Object;)Ljava/lang/String;

    .line 26
    .line 27
    .line 28
    move-result-object v2

    .line 29
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 30
    .line 31
    .line 32
    const/16 v2, 0x7d

    .line 33
    .line 34
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 35
    .line 36
    .line 37
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 38
    .line 39
    .line 40
    move-result-object v1

    .line 41
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 42
    .line 43
    .line 44
    const/16 v1, 0x40

    .line 45
    .line 46
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 47
    .line 48
    .line 49
    invoke-static {p0}, Lf;->d(Ljava/lang/Object;)Ljava/lang/String;

    .line 50
    .line 51
    .line 52
    move-result-object p0

    .line 53
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 54
    .line 55
    .line 56
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 57
    .line 58
    .line 59
    move-result-object p0

    .line 60
    return-object p0
.end method

.method public final u(Ljava/lang/Object;)V
    .registers 2

    .line 1
    return-void
.end method

.method public final v(Ll1;)V
    .registers 10

    .line 1
    new-instance v0, Lc4;

    .line 2
    .line 3
    invoke-direct {v0}, Li3;-><init>()V

    .line 4
    .line 5
    .line 6
    iget-boolean v1, p1, Ll1;->a:Z

    .line 7
    .line 8
    if-eqz v1, :cond_0

    .line 9
    .line 10
    move-object v7, v0

    .line 11
    goto :goto_0

    .line 12
    :cond_0
    new-instance v1, Le2;

    .line 13
    .line 14
    invoke-direct {v1, v0}, Le2;-><init>(Lc4;)V

    .line 15
    .line 16
    .line 17
    move-object v7, v1

    .line 18
    :goto_0
    sget-object v2, Lj;->a:Lsun/misc/Unsafe;

    .line 19
    .line 20
    sget-wide v4, Ly2;->b:J

    .line 21
    .line 22
    move-object v3, p0

    .line 23
    move-object v6, p1

    .line 24
    invoke-virtual/range {v2 .. v7}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 25
    .line 26
    .line 27
    move-result p0

    .line 28
    if-nez p0, :cond_1

    .line 29
    .line 30
    invoke-virtual {v2, v3, v4, v5}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 31
    .line 32
    .line 33
    move-result-object p0

    .line 34
    if-eq p0, v6, :cond_2

    .line 35
    .line 36
    :cond_1
    return-void

    .line 37
    :cond_2
    move-object p0, v3

    .line 38
    move-object p1, v6

    .line 39
    goto :goto_0
.end method

.method public final w(Lu2;)V
    .registers 16

    .line 1
    new-instance v5, Lc4;

    .line 2
    .line 3
    invoke-direct {v5}, Li3;-><init>()V

    .line 4
    .line 5
    .line 6
    sget-object v0, Lj;->a:Lsun/misc/Unsafe;

    .line 7
    .line 8
    sget-wide v1, Li3;->b:J

    .line 9
    .line 10
    invoke-virtual {v0, v5, v1, v2, p1}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 11
    .line 12
    .line 13
    sget-wide v6, Li3;->a:J

    .line 14
    .line 15
    invoke-virtual {v0, v5, v6, v7, p1}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 16
    .line 17
    .line 18
    :goto_0
    invoke-virtual {p1}, Li3;->h()Ljava/lang/Object;

    .line 19
    .line 20
    .line 21
    move-result-object v0

    .line 22
    if-eq v0, p1, :cond_0

    .line 23
    .line 24
    move-object v1, p1

    .line 25
    goto :goto_2

    .line 26
    :cond_0
    :goto_1
    sget-object v0, Lj;->a:Lsun/misc/Unsafe;

    .line 27
    .line 28
    sget-wide v2, Li3;->a:J

    .line 29
    .line 30
    move-object v4, p1

    .line 31
    move-object v1, p1

    .line 32
    invoke-virtual/range {v0 .. v5}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 33
    .line 34
    .line 35
    move-result p1

    .line 36
    if-eqz p1, :cond_3

    .line 37
    .line 38
    invoke-virtual {v5, v1}, Li3;->g(Li3;)V

    .line 39
    .line 40
    .line 41
    :goto_2
    invoke-virtual {v1}, Li3;->i()Li3;

    .line 42
    .line 43
    .line 44
    move-result-object v13

    .line 45
    :goto_3
    sget-object v8, Lj;->a:Lsun/misc/Unsafe;

    .line 46
    .line 47
    sget-wide v10, Ly2;->b:J

    .line 48
    .line 49
    move-object v9, p0

    .line 50
    move-object v12, v1

    .line 51
    invoke-virtual/range {v8 .. v13}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 52
    .line 53
    .line 54
    move-result p0

    .line 55
    if-nez p0, :cond_1

    .line 56
    .line 57
    invoke-virtual {v8, v9, v10, v11}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 58
    .line 59
    .line 60
    move-result-object p0

    .line 61
    if-eq p0, v1, :cond_2

    .line 62
    .line 63
    :cond_1
    return-void

    .line 64
    :cond_2
    move-object p0, v9

    .line 65
    goto :goto_3

    .line 66
    :cond_3
    move-object v9, p0

    .line 67
    invoke-virtual {v0, v1, v6, v7}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 68
    .line 69
    .line 70
    move-result-object p0

    .line 71
    move-object p1, v1

    .line 72
    if-eq p0, v1, :cond_4

    .line 73
    .line 74
    move-object p0, v9

    .line 75
    goto :goto_0

    .line 76
    :cond_4
    move-object p0, v9

    .line 77
    goto :goto_1
.end method

.method public final y(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 16

    .line 1
    instance-of v0, p1, Lf2;

    .line 2
    .line 3
    if-nez v0, :cond_0

    .line 4
    .line 5
    sget-object p0, Lf;->b:Lb6;

    .line 6
    .line 7
    return-object p0

    .line 8
    :cond_0
    instance-of v0, p1, Ll1;

    .line 9
    .line 10
    if-nez v0, :cond_1

    .line 11
    .line 12
    instance-of v0, p1, Lu2;

    .line 13
    .line 14
    if-eqz v0, :cond_5

    .line 15
    .line 16
    :cond_1
    instance-of v0, p1, Lp;

    .line 17
    .line 18
    if-nez v0, :cond_5

    .line 19
    .line 20
    instance-of v0, p2, Lb0;

    .line 21
    .line 22
    if-nez v0, :cond_5

    .line 23
    .line 24
    move-object v5, p1

    .line 25
    check-cast v5, Lf2;

    .line 26
    .line 27
    sget-boolean p1, Li1;->a:Z

    .line 28
    .line 29
    instance-of p1, p2, Lf2;

    .line 30
    .line 31
    if-eqz p1, :cond_2

    .line 32
    .line 33
    new-instance p1, Ld1;

    .line 34
    .line 35
    move-object v0, p2

    .line 36
    check-cast v0, Lf2;

    .line 37
    .line 38
    invoke-direct {p1, v0}, Ld1;-><init>(Lf2;)V

    .line 39
    .line 40
    .line 41
    move-object v6, p1

    .line 42
    goto :goto_0

    .line 43
    :cond_2
    move-object v6, p2

    .line 44
    :goto_0
    sget-object v1, Lj;->a:Lsun/misc/Unsafe;

    .line 45
    .line 46
    sget-wide v3, Ly2;->b:J

    .line 47
    .line 48
    move-object v2, p0

    .line 49
    invoke-virtual/range {v1 .. v6}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 50
    .line 51
    .line 52
    move-result p0

    .line 53
    if-eqz p0, :cond_3

    .line 54
    .line 55
    invoke-virtual {v2, v5, p2}, Ly2;->k(Lf2;Ljava/lang/Object;)V

    .line 56
    .line 57
    .line 58
    return-object p2

    .line 59
    :cond_3
    invoke-virtual {v1, v2, v3, v4}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 60
    .line 61
    .line 62
    move-result-object p0

    .line 63
    if-eq p0, v5, :cond_4

    .line 64
    .line 65
    sget-object p0, Lf;->d:Lb6;

    .line 66
    .line 67
    return-object p0

    .line 68
    :cond_4
    move-object p0, v2

    .line 69
    goto :goto_0

    .line 70
    :cond_5
    move-object v2, p0

    .line 71
    move-object v11, p1

    .line 72
    check-cast v11, Lf2;

    .line 73
    .line 74
    invoke-virtual {v2, v11}, Ly2;->o(Lf2;)Lc4;

    .line 75
    .line 76
    .line 77
    move-result-object p0

    .line 78
    if-nez p0, :cond_6

    .line 79
    .line 80
    sget-object p0, Lf;->d:Lb6;

    .line 81
    .line 82
    return-object p0

    .line 83
    :cond_6
    instance-of p1, v11, Lx2;

    .line 84
    .line 85
    const/4 v0, 0x0

    .line 86
    if-eqz p1, :cond_7

    .line 87
    .line 88
    move-object p1, v11

    .line 89
    check-cast p1, Lx2;

    .line 90
    .line 91
    goto :goto_1

    .line 92
    :cond_7
    move-object p1, v0

    .line 93
    :goto_1
    if-nez p1, :cond_8

    .line 94
    .line 95
    new-instance p1, Lx2;

    .line 96
    .line 97
    invoke-direct {p1, p0, v0}, Lx2;-><init>(Lc4;Ljava/lang/Throwable;)V

    .line 98
    .line 99
    .line 100
    :cond_8
    move-object v12, p1

    .line 101
    monitor-enter v12

    .line 102
    :try_start_0
    invoke-virtual {v12}, Lx2;->f()Z

    .line 103
    .line 104
    .line 105
    move-result p1

    .line 106
    if-eqz p1, :cond_9

    .line 107
    .line 108
    sget-object p0, Lf;->b:Lb6;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 109
    .line 110
    monitor-exit v12

    .line 111
    return-object p0

    .line 112
    :cond_9
    :try_start_1
    sget-object p1, Lj;->a:Lsun/misc/Unsafe;

    .line 113
    .line 114
    sget-wide v3, Lx2;->c:J

    .line 115
    .line 116
    const/4 v1, 0x1

    .line 117
    invoke-virtual {p1, v12, v3, v4, v1}, Lsun/misc/Unsafe;->putIntVolatile(Ljava/lang/Object;JI)V

    .line 118
    .line 119
    .line 120
    if-eq v12, v11, :cond_b

    .line 121
    .line 122
    :cond_a
    sget-object v7, Lj;->a:Lsun/misc/Unsafe;

    .line 123
    .line 124
    sget-wide v9, Ly2;->b:J

    .line 125
    .line 126
    move-object v8, v2

    .line 127
    invoke-virtual/range {v7 .. v12}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 128
    .line 129
    .line 130
    move-result p1

    .line 131
    move-object v2, v8

    .line 132
    if-nez p1, :cond_b

    .line 133
    .line 134
    invoke-virtual {v7, v2, v9, v10}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 135
    .line 136
    .line 137
    move-result-object p1

    .line 138
    if-eq p1, v11, :cond_a

    .line 139
    .line 140
    sget-object p0, Lf;->d:Lb6;
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 141
    .line 142
    monitor-exit v12

    .line 143
    return-object p0

    .line 144
    :cond_b
    :try_start_2
    sget-boolean p1, Li1;->a:Z

    .line 145
    .line 146
    invoke-virtual {v12}, Lx2;->e()Z

    .line 147
    .line 148
    .line 149
    move-result p1

    .line 150
    instance-of v1, p2, Lb0;

    .line 151
    .line 152
    if-eqz v1, :cond_c

    .line 153
    .line 154
    move-object v1, p2

    .line 155
    check-cast v1, Lb0;

    .line 156
    .line 157
    goto :goto_2

    .line 158
    :cond_c
    move-object v1, v0

    .line 159
    :goto_2
    if-eqz v1, :cond_d

    .line 160
    .line 161
    iget-object v1, v1, Lb0;->a:Ljava/lang/Throwable;

    .line 162
    .line 163
    invoke-virtual {v12, v1}, Lx2;->a(Ljava/lang/Throwable;)V

    .line 164
    .line 165
    .line 166
    :cond_d
    invoke-virtual {v12}, Lx2;->b()Ljava/lang/Throwable;

    .line 167
    .line 168
    .line 169
    move-result-object v1
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_0

    .line 170
    if-nez p1, :cond_e

    .line 171
    .line 172
    move-object v0, v1

    .line 173
    :cond_e
    monitor-exit v12

    .line 174
    if-eqz v0, :cond_f

    .line 175
    .line 176
    invoke-virtual {v2, p0, v0}, Ly2;->t(Lc4;Ljava/lang/Throwable;)V

    .line 177
    .line 178
    .line 179
    :cond_f
    invoke-static {p0}, Ly2;->s(Li3;)Lp;

    .line 180
    .line 181
    .line 182
    move-result-object p1

    .line 183
    if-eqz p1, :cond_10

    .line 184
    .line 185
    invoke-virtual {v2, v12, p1, p2}, Ly2;->z(Lx2;Lp;Ljava/lang/Object;)Z

    .line 186
    .line 187
    .line 188
    move-result p1

    .line 189
    if-eqz p1, :cond_10

    .line 190
    .line 191
    sget-object p0, Lf;->c:Lb6;

    .line 192
    .line 193
    return-object p0

    .line 194
    :cond_10
    new-instance p1, Lg3;

    .line 195
    .line 196
    const/4 v0, 0x2

    .line 197
    invoke-direct {p1, v0}, Lg3;-><init>(I)V

    .line 198
    .line 199
    .line 200
    invoke-virtual {p0, p1, v0}, Li3;->e(Li3;I)Z

    .line 201
    .line 202
    .line 203
    invoke-static {p0}, Ly2;->s(Li3;)Lp;

    .line 204
    .line 205
    .line 206
    move-result-object p0

    .line 207
    if-eqz p0, :cond_11

    .line 208
    .line 209
    invoke-virtual {v2, v12, p0, p2}, Ly2;->z(Lx2;Lp;Ljava/lang/Object;)Z

    .line 210
    .line 211
    .line 212
    move-result p0

    .line 213
    if-eqz p0, :cond_11

    .line 214
    .line 215
    sget-object p0, Lf;->c:Lb6;

    .line 216
    .line 217
    return-object p0

    .line 218
    :cond_11
    invoke-virtual {v2, v12, p2}, Ly2;->m(Lx2;Ljava/lang/Object;)Ljava/lang/Object;

    .line 219
    .line 220
    .line 221
    move-result-object p0

    .line 222
    return-object p0

    .line 223
    :catchall_0
    move-exception v0

    .line 224
    move-object p0, v0

    .line 225
    monitor-exit v12

    .line 226
    throw p0
.end method

.method public final z(Lx2;Lp;Ljava/lang/Object;)Z
    .registers 7

    .line 1
    :cond_0
    iget-object v0, p2, Lp;->e:Ly2;

    .line 2
    .line 3
    new-instance v1, Lw2;

    .line 4
    .line 5
    invoke-direct {v1, p0, p1, p2, p3}, Lw2;-><init>(Ly2;Lx2;Lp;Ljava/lang/Object;)V

    .line 6
    .line 7
    .line 8
    const/4 v2, 0x0

    .line 9
    invoke-virtual {v0, v2, v1}, Ly2;->r(ZLu2;)Lk1;

    .line 10
    .line 11
    .line 12
    move-result-object v0

    .line 13
    sget-object v1, Le4;->a:Le4;

    .line 14
    .line 15
    if-eq v0, v1, :cond_1

    .line 16
    .line 17
    const/4 p0, 0x1

    .line 18
    return p0

    .line 19
    :cond_1
    invoke-static {p2}, Ly2;->s(Li3;)Lp;

    .line 20
    .line 21
    .line 22
    move-result-object p2

    .line 23
    if-nez p2, :cond_0

    .line 24
    .line 25
    return v2
.end method
