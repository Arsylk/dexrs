.class public abstract Ly8;
.super Ljava/lang/Object;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# static fields
.field public static final a:[Ljava/lang/Object;

.field public static final b:Lp2;

.field public static final c:Lp2;

.field public static final d:Lp2;

.field public static final e:Lp2;

.field public static final f:Lp2;

.field public static final g:Ls3;

.field public static final h:Ls3;

.field public static final i:Lp2;

.field public static final j:Lw0;

.field public static final k:Lw0;

.field public static final l:Lw0;


# direct methods
.method static synthetic constructor <clinit>()V
    .registers 3

    .line 1
    const/4 v0, 0x0

    .line 2
    new-array v0, v0, [Ljava/lang/Object;

    .line 3
    .line 4
    sput-object v0, Ly8;->a:[Ljava/lang/Object;

    .line 5
    .line 6
    new-instance v0, Lp2;

    .line 7
    .line 8
    const-string v1, "COMPLETING_ALREADY"

    .line 9
    .line 10
    const/4 v2, 0x3

    .line 11
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 12
    .line 13
    .line 14
    sput-object v0, Ly8;->b:Lp2;

    .line 15
    .line 16
    new-instance v0, Lp2;

    .line 17
    .line 18
    const-string v1, "COMPLETING_WAITING_CHILDREN"

    .line 19
    .line 20
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 21
    .line 22
    .line 23
    sput-object v0, Ly8;->c:Lp2;

    .line 24
    .line 25
    new-instance v0, Lp2;

    .line 26
    .line 27
    const-string v1, "COMPLETING_RETRY"

    .line 28
    .line 29
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 30
    .line 31
    .line 32
    sput-object v0, Ly8;->d:Lp2;

    .line 33
    .line 34
    new-instance v0, Lp2;

    .line 35
    .line 36
    const-string v1, "TOO_LATE_TO_CANCEL"

    .line 37
    .line 38
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 39
    .line 40
    .line 41
    sput-object v0, Ly8;->e:Lp2;

    .line 42
    .line 43
    new-instance v0, Lp2;

    .line 44
    .line 45
    const-string v1, "SEALED"

    .line 46
    .line 47
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 48
    .line 49
    .line 50
    sput-object v0, Ly8;->f:Lp2;

    .line 51
    .line 52
    new-instance v0, Ls3;

    .line 53
    .line 54
    const/4 v1, 0x0

    .line 55
    invoke-direct {v0, v1}, Ls3;-><init>(Z)V

    .line 56
    .line 57
    .line 58
    sput-object v0, Ly8;->g:Ls3;

    .line 59
    .line 60
    new-instance v0, Ls3;

    .line 61
    .line 62
    const/4 v1, 0x1

    .line 63
    invoke-direct {v0, v1}, Ls3;-><init>(Z)V

    .line 64
    .line 65
    .line 66
    sput-object v0, Ly8;->h:Ls3;

    .line 67
    .line 68
    new-instance v0, Lp2;

    .line 69
    .line 70
    const-string v1, "NO_THREAD_ELEMENTS"

    .line 71
    .line 72
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 73
    .line 74
    .line 75
    sput-object v0, Ly8;->i:Lp2;

    .line 76
    .line 77
    new-instance v0, Lw0;

    .line 78
    .line 79
    const/4 v1, 0x6

    .line 80
    invoke-direct {v0, v1}, Lw0;-><init>(B)V

    .line 81
    .line 82
    .line 83
    sput-object v0, Ly8;->j:Lw0;

    .line 84
    .line 85
    new-instance v0, Lw0;

    .line 86
    .line 87
    const/4 v1, 0x7

    .line 88
    invoke-direct {v0, v1}, Lw0;-><init>(B)V

    .line 89
    .line 90
    .line 91
    sput-object v0, Ly8;->k:Lw0;

    .line 92
    .line 93
    new-instance v0, Lw0;

    .line 94
    .line 95
    const/16 v1, 0x8

    .line 96
    .line 97
    invoke-direct {v0, v1}, Lw0;-><init>(B)V

    .line 98
    .line 99
    .line 100
    sput-object v0, Ly8;->l:Lw0;

    .line 101
    .line 102
    return-void
.end method

.method public static a(ILjava/lang/Object;)V
    .registers 4

    .line 1
    if-eqz p1, :cond_6

    .line 2
    .line 3
    instance-of v0, p1, Ln5;

    .line 4
    .line 5
    if-eqz v0, :cond_5

    .line 6
    .line 7
    instance-of v0, p1, Lo5;

    .line 8
    .line 9
    if-eqz v0, :cond_0

    .line 10
    .line 11
    move-object v0, p1

    .line 12
    check-cast v0, Lo5;

    .line 13
    .line 14
    invoke-interface {v0}, Lo5;->b()I

    .line 15
    .line 16
    .line 17
    move-result v0

    .line 18
    goto :goto_0

    .line 19
    :cond_0
    instance-of v0, p1, Ln6;

    .line 20
    .line 21
    if-eqz v0, :cond_1

    .line 22
    .line 23
    const/4 v0, 0x0

    .line 24
    goto :goto_0

    .line 25
    :cond_1
    instance-of v0, p1, Lc5;

    .line 26
    .line 27
    if-eqz v0, :cond_2

    .line 28
    .line 29
    const/4 v0, 0x1

    .line 30
    goto :goto_0

    .line 31
    :cond_2
    instance-of v0, p1, Lg5;

    .line 32
    .line 33
    if-eqz v0, :cond_3

    .line 34
    .line 35
    const/4 v0, 0x2

    .line 36
    goto :goto_0

    .line 37
    :cond_3
    instance-of v0, p1, Lq7;

    .line 38
    .line 39
    if-eqz v0, :cond_4

    .line 40
    .line 41
    const/4 v0, 0x3

    .line 42
    goto :goto_0

    .line 43
    :cond_4
    const/4 v0, -0x1

    .line 44
    :goto_0
    if-eq v0, p0, :cond_6

    .line 45
    .line 46
    :cond_5
    new-instance v0, Ljava/lang/StringBuilder;

    .line 47
    .line 48
    const-string v1, "kotlin.jvm.functions.Function"

    .line 49
    .line 50
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 51
    .line 52
    .line 53
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 54
    .line 55
    .line 56
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 57
    .line 58
    .line 59
    move-result-object p0

    .line 60
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 61
    .line 62
    .line 63
    move-result-object p1

    .line 64
    invoke-virtual {p1}, Ljava/lang/Class;->getName()Ljava/lang/String;

    .line 65
    .line 66
    .line 67
    move-result-object p1

    .line 68
    new-instance v0, Ljava/lang/StringBuilder;

    .line 69
    .line 70
    invoke-direct {v0, p1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 71
    .line 72
    .line 73
    const-string p1, " cannot be cast to "

    .line 74
    .line 75
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 76
    .line 77
    .line 78
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 79
    .line 80
    .line 81
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 82
    .line 83
    .line 84
    move-result-object p0

    .line 85
    new-instance p1, Ljava/lang/ClassCastException;

    .line 86
    .line 87
    invoke-direct {p1, p0}, Ljava/lang/ClassCastException;-><init>(Ljava/lang/String;)V

    .line 88
    .line 89
    .line 90
    const-class p0, Ly8;

    .line 91
    .line 92
    invoke-virtual {p0}, Ljava/lang/Class;->getName()Ljava/lang/String;

    .line 93
    .line 94
    .line 95
    move-result-object p0

    .line 96
    invoke-static {p1, p0}, Lw5;->l(Ljava/lang/RuntimeException;Ljava/lang/String;)V

    .line 97
    .line 98
    .line 99
    throw p1

    .line 100
    :cond_6
    return-void
.end method

.method public static final b(JLg1;)Ljava/lang/Object;
    .registers 6

    .line 1
    const-wide/16 v0, 0x0

    .line 2
    .line 3
    cmp-long v0, p0, v0

    .line 4
    .line 5
    if-lez v0, :cond_1

    .line 6
    .line 7
    new-instance v0, Lz;

    .line 8
    .line 9
    invoke-static {p2}, Ly8;->g(Lf1;)Lf1;

    .line 10
    .line 11
    .line 12
    move-result-object p2

    .line 13
    const/4 v1, 0x1

    .line 14
    invoke-direct {v0, v1, p2}, Lz;-><init>(ILf1;)V

    .line 15
    .line 16
    .line 17
    invoke-virtual {v0}, Lz;->t()V

    .line 18
    .line 19
    .line 20
    const-wide v1, 0x7fffffffffffffffL

    .line 21
    .line 22
    .line 23
    .line 24
    .line 25
    cmp-long p2, p0, v1

    .line 26
    .line 27
    if-gez p2, :cond_0

    .line 28
    .line 29
    iget-object p2, v0, Lz;->e:Ll1;

    .line 30
    .line 31
    invoke-static {p2}, Ly8;->c(Ll1;)Lh3;

    .line 32
    .line 33
    .line 34
    move-result-object p2

    .line 35
    invoke-interface {p2, p0, p1, v0}, Lh3;->g(JLz;)V

    .line 36
    .line 37
    .line 38
    :cond_0
    invoke-virtual {v0}, Lz;->s()Ljava/lang/Object;

    .line 39
    .line 40
    .line 41
    move-result-object p0

    .line 42
    sget-object p1, Lx1;->b:Lx1;

    .line 43
    .line 44
    if-ne p0, p1, :cond_1

    .line 45
    .line 46
    return-object p0

    .line 47
    :cond_1
    sget-object p0, Lc9;->a:Lc9;

    .line 48
    .line 49
    return-object p0
.end method

.method public static final c(Ll1;)Lh3;
    .registers 2

    .line 1
    sget-object v0, Lh1;->b:Lh1;

    .line 2
    .line 3
    invoke-interface {p0, v0}, Ll1;->b(Lk1;)Lj1;

    .line 4
    .line 5
    .line 6
    move-result-object p0

    .line 7
    instance-of v0, p0, Lh3;

    .line 8
    .line 9
    if-eqz v0, :cond_0

    .line 10
    .line 11
    check-cast p0, Lh3;

    .line 12
    .line 13
    goto :goto_0

    .line 14
    :cond_0
    const/4 p0, 0x0

    .line 15
    :goto_0
    if-nez p0, :cond_1

    .line 16
    .line 17
    sget-object p0, Le3;->a:Ld3;

    .line 18
    .line 19
    :cond_1
    return-object p0
.end method

.method public static final d(Lf1;)Lz;
    .registers 10

    .line 1
    instance-of v0, p0, Lk3;

    .line 2
    .line 3
    if-nez v0, :cond_0

    .line 4
    .line 5
    new-instance v0, Lz;

    .line 6
    .line 7
    const/4 v1, 0x1

    .line 8
    invoke-direct {v0, v1, p0}, Lz;-><init>(ILf1;)V

    .line 9
    .line 10
    .line 11
    return-object v0

    .line 12
    :cond_0
    move-object v3, p0

    .line 13
    check-cast v3, Lk3;

    .line 14
    .line 15
    sget-object v7, Lc3;->c:Lp2;

    .line 16
    .line 17
    sget-wide v0, Lk3;->h:J

    .line 18
    .line 19
    :cond_1
    :goto_0
    sget-object v2, Li;->a:Lsun/misc/Unsafe;

    .line 20
    .line 21
    invoke-virtual {v2, v3, v0, v1}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 22
    .line 23
    .line 24
    move-result-object v6

    .line 25
    const/4 v8, 0x0

    .line 26
    if-nez v6, :cond_2

    .line 27
    .line 28
    invoke-virtual {v2, v3, v0, v1, v7}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 29
    .line 30
    .line 31
    move-object v6, v8

    .line 32
    goto :goto_1

    .line 33
    :cond_2
    instance-of v2, v6, Lz;

    .line 34
    .line 35
    if-eqz v2, :cond_7

    .line 36
    .line 37
    :cond_3
    sget-object v2, Li;->a:Lsun/misc/Unsafe;

    .line 38
    .line 39
    sget-wide v4, Lk3;->h:J

    .line 40
    .line 41
    invoke-virtual/range {v2 .. v7}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 42
    .line 43
    .line 44
    move-result v4

    .line 45
    if-eqz v4, :cond_6

    .line 46
    .line 47
    check-cast v6, Lz;

    .line 48
    .line 49
    :goto_1
    if-eqz v6, :cond_5

    .line 50
    .line 51
    sget-boolean v0, La3;->a:Z

    .line 52
    .line 53
    sget-wide v0, Lz;->h:J

    .line 54
    .line 55
    invoke-virtual {v2, v6, v0, v1}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 56
    .line 57
    .line 58
    move-result-object v3

    .line 59
    instance-of v4, v3, Ly0;

    .line 60
    .line 61
    if-eqz v4, :cond_4

    .line 62
    .line 63
    check-cast v3, Ly0;

    .line 64
    .line 65
    iget-object v3, v3, Ly0;->d:Ljava/lang/Object;

    .line 66
    .line 67
    if-eqz v3, :cond_4

    .line 68
    .line 69
    invoke-virtual {v6}, Lz;->o()V

    .line 70
    .line 71
    .line 72
    goto :goto_2

    .line 73
    :cond_4
    const v3, 0x1fffffff

    .line 74
    .line 75
    .line 76
    sget-wide v4, Lz;->f:J

    .line 77
    .line 78
    invoke-virtual {v2, v6, v4, v5, v3}, Lsun/misc/Unsafe;->putIntVolatile(Ljava/lang/Object;JI)V

    .line 79
    .line 80
    .line 81
    sget-object v3, Lf;->a:Lf;

    .line 82
    .line 83
    invoke-virtual {v2, v6, v0, v1, v3}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 84
    .line 85
    .line 86
    move-object v8, v6

    .line 87
    :goto_2
    if-eqz v8, :cond_5

    .line 88
    .line 89
    return-object v8

    .line 90
    :cond_5
    new-instance v0, Lz;

    .line 91
    .line 92
    const/4 v1, 0x2

    .line 93
    invoke-direct {v0, v1, p0}, Lz;-><init>(ILf1;)V

    .line 94
    .line 95
    .line 96
    return-object v0

    .line 97
    :cond_6
    invoke-virtual {v2, v3, v0, v1}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 98
    .line 99
    .line 100
    move-result-object v2

    .line 101
    if-eq v2, v6, :cond_3

    .line 102
    .line 103
    goto :goto_0

    .line 104
    :cond_7
    if-eq v6, v7, :cond_1

    .line 105
    .line 106
    instance-of v2, v6, Ljava/lang/Throwable;

    .line 107
    .line 108
    if-nez v2, :cond_1

    .line 109
    .line 110
    const-string p0, "Inconsistent state "

    .line 111
    .line 112
    invoke-static {p0, v6}, Lq;->d(Ljava/lang/String;Ljava/lang/Object;)V

    .line 113
    .line 114
    .line 115
    return-object v8
.end method

.method public static final e(Ljava/lang/Object;)Lu7;
    .registers 2

    .line 1
    sget-object v0, Ly7;->a:Lp2;

    .line 2
    .line 3
    if-eq p0, v0, :cond_0

    .line 4
    .line 5
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 6
    .line 7
    .line 8
    check-cast p0, Lu7;

    .line 9
    .line 10
    return-object p0

    .line 11
    :cond_0
    const-string p0, "Does not contain segment"

    .line 12
    .line 13
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 14
    .line 15
    .line 16
    const/4 p0, 0x0

    .line 17
    return-object p0
.end method

.method public static final f(Ll1;Ljava/lang/Throwable;)V
    .registers 6

    .line 1
    sget-object v0, Lq1;->a:Ljava/util/List;

    .line 2
    .line 3
    invoke-interface {v0}, Ljava/util/Collection;->iterator()Ljava/util/Iterator;

    .line 4
    .line 5
    .line 6
    move-result-object v0

    .line 7
    :goto_0
    invoke-interface {v0}, Ljava/util/Iterator;->hasNext()Z

    .line 8
    .line 9
    .line 10
    move-result v1

    .line 11
    if-nez v1, :cond_0

    .line 12
    .line 13
    :try_start_0
    new-instance v0, Li3;

    .line 14
    .line 15
    invoke-direct {v0, p0}, Li3;-><init>(Ll1;)V

    .line 16
    .line 17
    .line 18
    invoke-static {p1, v0}, Lc3;->a(Ljava/lang/Throwable;Ljava/lang/Throwable;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 19
    .line 20
    .line 21
    :catchall_0
    invoke-static {}, Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;

    .line 22
    .line 23
    .line 24
    move-result-object p0

    .line 25
    invoke-virtual {p0}, Ljava/lang/Thread;->getUncaughtExceptionHandler()Ljava/lang/Thread$UncaughtExceptionHandler;

    .line 26
    .line 27
    .line 28
    move-result-object v0

    .line 29
    invoke-interface {v0, p0, p1}, Ljava/lang/Thread$UncaughtExceptionHandler;->uncaughtException(Ljava/lang/Thread;Ljava/lang/Throwable;)V

    .line 30
    .line 31
    .line 32
    return-void

    .line 33
    :cond_0
    invoke-interface {v0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 34
    .line 35
    .line 36
    move-result-object v1

    .line 37
    if-nez v1, :cond_2

    .line 38
    .line 39
    const/4 v1, 0x0

    .line 40
    :try_start_1
    throw v1
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_1

    .line 41
    :catchall_1
    move-exception v1

    .line 42
    if-ne p1, v1, :cond_1

    .line 43
    .line 44
    move-object v2, p1

    .line 45
    goto :goto_1

    .line 46
    :cond_1
    new-instance v2, Ljava/lang/RuntimeException;

    .line 47
    .line 48
    const-string v3, "Exception while trying to handle coroutine exception"

    .line 49
    .line 50
    invoke-direct {v2, v3, v1}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .line 51
    .line 52
    .line 53
    invoke-static {v2, p1}, Lc3;->a(Ljava/lang/Throwable;Ljava/lang/Throwable;)V

    .line 54
    .line 55
    .line 56
    :goto_1
    invoke-static {}, Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;

    .line 57
    .line 58
    .line 59
    move-result-object v1

    .line 60
    invoke-virtual {v1}, Ljava/lang/Thread;->getUncaughtExceptionHandler()Ljava/lang/Thread$UncaughtExceptionHandler;

    .line 61
    .line 62
    .line 63
    move-result-object v3

    .line 64
    invoke-interface {v3, v1, v2}, Ljava/lang/Thread$UncaughtExceptionHandler;->uncaughtException(Ljava/lang/Thread;Ljava/lang/Throwable;)V

    .line 65
    .line 66
    .line 67
    goto :goto_0

    .line 68
    :cond_2
    new-instance p0, Ljava/lang/ClassCastException;

    .line 69
    .line 70
    invoke-direct {p0}, Ljava/lang/ClassCastException;-><init>()V

    .line 71
    .line 72
    .line 73
    throw p0
.end method

.method public static g(Lf1;)Lf1;
    .registers 3

    .line 1
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    instance-of v0, p0, Lg1;

    .line 5
    .line 6
    if-eqz v0, :cond_0

    .line 7
    .line 8
    move-object v0, p0

    .line 9
    check-cast v0, Lg1;

    .line 10
    .line 11
    goto :goto_0

    .line 12
    :cond_0
    const/4 v0, 0x0

    .line 13
    :goto_0
    if-eqz v0, :cond_2

    .line 14
    .line 15
    iget-object p0, v0, Lg1;->d:Lf1;

    .line 16
    .line 17
    if-nez p0, :cond_2

    .line 18
    .line 19
    invoke-virtual {v0}, Lg1;->g()Ll1;

    .line 20
    .line 21
    .line 22
    move-result-object p0

    .line 23
    sget-object v1, Lh1;->b:Lh1;

    .line 24
    .line 25
    invoke-interface {p0, v1}, Ll1;->b(Lk1;)Lj1;

    .line 26
    .line 27
    .line 28
    move-result-object p0

    .line 29
    check-cast p0, Lo1;

    .line 30
    .line 31
    if-eqz p0, :cond_1

    .line 32
    .line 33
    new-instance v1, Lk3;

    .line 34
    .line 35
    invoke-direct {v1, p0, v0}, Lk3;-><init>(Lo1;Lg1;)V

    .line 36
    .line 37
    .line 38
    goto :goto_1

    .line 39
    :cond_1
    move-object v1, v0

    .line 40
    :goto_1
    iput-object v1, v0, Lg1;->d:Lf1;

    .line 41
    .line 42
    return-object v1

    .line 43
    :cond_2
    return-object p0
.end method

.method public static final h(Ljava/lang/Object;)Z
    .registers 2

    .line 1
    sget-object v0, Ly7;->a:Lp2;

    .line 2
    .line 3
    if-ne p0, v0, :cond_0

    .line 4
    .line 5
    const/4 p0, 0x1

    .line 6
    return p0

    .line 7
    :cond_0
    const/4 p0, 0x0

    .line 8
    return p0
.end method

.method public static final i(Lf1;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    instance-of v0, p1, La1;

    .line 2
    .line 3
    if-eqz v0, :cond_1

    .line 4
    .line 5
    check-cast p1, La1;

    .line 6
    .line 7
    iget-object p1, p1, La1;->a:Ljava/lang/Throwable;

    .line 8
    .line 9
    sget-boolean v0, La3;->b:Z

    .line 10
    .line 11
    if-eqz v0, :cond_0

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
    move-result-object p1

    .line 23
    :cond_0
    invoke-static {p1}, Lw5;->c(Ljava/lang/Throwable;)Ll7;

    .line 24
    .line 25
    .line 26
    move-result-object p0

    .line 27
    return-object p0

    .line 28
    :cond_1
    return-object p1
.end method

.method public static final j(Ll1;Ljava/lang/Object;)V
    .registers 5

    .line 1
    sget-object v0, Ly8;->i:Lp2;

    .line 2
    .line 3
    if-eq p1, v0, :cond_0

    .line 4
    .line 5
    instance-of v0, p1, Lu8;

    .line 6
    .line 7
    if-eqz v0, :cond_1

    .line 8
    .line 9
    check-cast p1, Lu8;

    .line 10
    .line 11
    iget-object p0, p1, Lu8;->c:[Lr1;

    .line 12
    .line 13
    array-length v0, p0

    .line 14
    add-int/lit8 v0, v0, -0x1

    .line 15
    .line 16
    if-ltz v0, :cond_0

    .line 17
    .line 18
    :goto_0
    add-int/lit8 v1, v0, -0x1

    .line 19
    .line 20
    aget-object v2, p0, v0

    .line 21
    .line 22
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 23
    .line 24
    .line 25
    iget-object v2, p1, Lu8;->b:[Ljava/lang/Object;

    .line 26
    .line 27
    aget-object v0, v2, v0

    .line 28
    .line 29
    check-cast v0, Ljava/lang/String;

    .line 30
    .line 31
    invoke-static {}, Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;

    .line 32
    .line 33
    .line 34
    move-result-object v2

    .line 35
    invoke-virtual {v2, v0}, Ljava/lang/Thread;->setName(Ljava/lang/String;)V

    .line 36
    .line 37
    .line 38
    if-ltz v1, :cond_0

    .line 39
    .line 40
    move v0, v1

    .line 41
    goto :goto_0

    .line 42
    :cond_0
    return-void

    .line 43
    :cond_1
    const/4 v0, 0x0

    .line 44
    sget-object v1, Ly8;->k:Lw0;

    .line 45
    .line 46
    invoke-interface {p0, v0, v1}, Ll1;->l(Ljava/lang/Object;Lg5;)Ljava/lang/Object;

    .line 47
    .line 48
    .line 49
    move-result-object p0

    .line 50
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 51
    .line 52
    .line 53
    check-cast p0, Lr1;

    .line 54
    .line 55
    check-cast p1, Ljava/lang/String;

    .line 56
    .line 57
    invoke-static {}, Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;

    .line 58
    .line 59
    .line 60
    move-result-object p0

    .line 61
    invoke-virtual {p0, p1}, Ljava/lang/Thread;->setName(Ljava/lang/String;)V

    .line 62
    .line 63
    .line 64
    return-void
.end method

.method public static final k(Ljava/util/Collection;)[Ljava/lang/Object;
    .registers 5

    .line 1
    invoke-interface {p0}, Ljava/util/Collection;->size()I

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    if-eqz v0, :cond_0

    .line 6
    .line 7
    invoke-interface {p0}, Ljava/util/Collection;->iterator()Ljava/util/Iterator;

    .line 8
    .line 9
    .line 10
    move-result-object p0

    .line 11
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    .line 12
    .line 13
    .line 14
    move-result v1

    .line 15
    if-nez v1, :cond_1

    .line 16
    .line 17
    :cond_0
    sget-object p0, Ly8;->a:[Ljava/lang/Object;

    .line 18
    .line 19
    return-object p0

    .line 20
    :cond_1
    new-array v0, v0, [Ljava/lang/Object;

    .line 21
    .line 22
    const/4 v1, 0x0

    .line 23
    :goto_0
    add-int/lit8 v2, v1, 0x1

    .line 24
    .line 25
    invoke-interface {p0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 26
    .line 27
    .line 28
    move-result-object v3

    .line 29
    aput-object v3, v0, v1

    .line 30
    .line 31
    array-length v1, v0

    .line 32
    if-lt v2, v1, :cond_5

    .line 33
    .line 34
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    .line 35
    .line 36
    .line 37
    move-result v1

    .line 38
    if-nez v1, :cond_2

    .line 39
    .line 40
    return-object v0

    .line 41
    :cond_2
    mul-int/lit8 v1, v2, 0x3

    .line 42
    .line 43
    add-int/lit8 v1, v1, 0x1

    .line 44
    .line 45
    ushr-int/lit8 v1, v1, 0x1

    .line 46
    .line 47
    if-gt v1, v2, :cond_3

    .line 48
    .line 49
    const v1, 0x7ffffffd

    .line 50
    .line 51
    .line 52
    if-lt v2, v1, :cond_3

    .line 53
    .line 54
    new-instance p0, Ljava/lang/OutOfMemoryError;

    .line 55
    .line 56
    invoke-direct {p0}, Ljava/lang/OutOfMemoryError;-><init>()V

    .line 57
    .line 58
    .line 59
    throw p0

    .line 60
    :cond_3
    invoke-static {v0, v1}, Ljava/util/Arrays;->copyOf([Ljava/lang/Object;I)[Ljava/lang/Object;

    .line 61
    .line 62
    .line 63
    move-result-object v0

    .line 64
    :cond_4
    move v1, v2

    .line 65
    goto :goto_0

    .line 66
    :cond_5
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    .line 67
    .line 68
    .line 69
    move-result v1

    .line 70
    if-nez v1, :cond_4

    .line 71
    .line 72
    invoke-static {v0, v2}, Ljava/util/Arrays;->copyOf([Ljava/lang/Object;I)[Ljava/lang/Object;

    .line 73
    .line 74
    .line 75
    move-result-object p0

    .line 76
    return-object p0
.end method

.method public static final l(Ljava/util/Collection;[Ljava/lang/Object;)[Ljava/lang/Object;
    .registers 7

    .line 1
    invoke-interface {p0}, Ljava/util/Collection;->size()I

    .line 2
    .line 3
    .line 4
    move-result v0

    .line 5
    const/4 v1, 0x0

    .line 6
    const/4 v2, 0x0

    .line 7
    if-nez v0, :cond_0

    .line 8
    .line 9
    array-length p0, p1

    .line 10
    if-lez p0, :cond_1

    .line 11
    .line 12
    aput-object v1, p1, v2

    .line 13
    .line 14
    return-object p1

    .line 15
    :cond_0
    invoke-interface {p0}, Ljava/util/Collection;->iterator()Ljava/util/Iterator;

    .line 16
    .line 17
    .line 18
    move-result-object p0

    .line 19
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    .line 20
    .line 21
    .line 22
    move-result v3

    .line 23
    if-nez v3, :cond_2

    .line 24
    .line 25
    array-length p0, p1

    .line 26
    if-lez p0, :cond_1

    .line 27
    .line 28
    aput-object v1, p1, v2

    .line 29
    .line 30
    :cond_1
    return-object p1

    .line 31
    :cond_2
    array-length v3, p1

    .line 32
    if-gt v0, v3, :cond_3

    .line 33
    .line 34
    move-object v0, p1

    .line 35
    goto :goto_0

    .line 36
    :cond_3
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 37
    .line 38
    .line 39
    move-result-object v3

    .line 40
    invoke-virtual {v3}, Ljava/lang/Class;->getComponentType()Ljava/lang/Class;

    .line 41
    .line 42
    .line 43
    move-result-object v3

    .line 44
    invoke-static {v3, v0}, Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;I)Ljava/lang/Object;

    .line 45
    .line 46
    .line 47
    move-result-object v0

    .line 48
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 49
    .line 50
    .line 51
    check-cast v0, [Ljava/lang/Object;

    .line 52
    .line 53
    :goto_0
    add-int/lit8 v3, v2, 0x1

    .line 54
    .line 55
    invoke-interface {p0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 56
    .line 57
    .line 58
    move-result-object v4

    .line 59
    aput-object v4, v0, v2

    .line 60
    .line 61
    array-length v2, v0

    .line 62
    if-lt v3, v2, :cond_7

    .line 63
    .line 64
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    .line 65
    .line 66
    .line 67
    move-result v2

    .line 68
    if-nez v2, :cond_4

    .line 69
    .line 70
    return-object v0

    .line 71
    :cond_4
    mul-int/lit8 v2, v3, 0x3

    .line 72
    .line 73
    add-int/lit8 v2, v2, 0x1

    .line 74
    .line 75
    ushr-int/lit8 v2, v2, 0x1

    .line 76
    .line 77
    if-gt v2, v3, :cond_5

    .line 78
    .line 79
    const v2, 0x7ffffffd

    .line 80
    .line 81
    .line 82
    if-lt v3, v2, :cond_5

    .line 83
    .line 84
    new-instance p0, Ljava/lang/OutOfMemoryError;

    .line 85
    .line 86
    invoke-direct {p0}, Ljava/lang/OutOfMemoryError;-><init>()V

    .line 87
    .line 88
    .line 89
    throw p0

    .line 90
    :cond_5
    invoke-static {v0, v2}, Ljava/util/Arrays;->copyOf([Ljava/lang/Object;I)[Ljava/lang/Object;

    .line 91
    .line 92
    .line 93
    move-result-object v0

    .line 94
    :cond_6
    move v2, v3

    .line 95
    goto :goto_0

    .line 96
    :cond_7
    invoke-interface {p0}, Ljava/util/Iterator;->hasNext()Z

    .line 97
    .line 98
    .line 99
    move-result v2

    .line 100
    if-nez v2, :cond_6

    .line 101
    .line 102
    if-ne v0, p1, :cond_8

    .line 103
    .line 104
    aput-object v1, p1, v3

    .line 105
    .line 106
    return-object p1

    .line 107
    :cond_8
    invoke-static {v0, v3}, Ljava/util/Arrays;->copyOf([Ljava/lang/Object;I)[Ljava/lang/Object;

    .line 108
    .line 109
    .line 110
    move-result-object p0

    .line 111
    return-object p0
.end method

.method public static final m(Lp2;Ljava/util/ArrayList;Lg1;)Ljava/lang/Object;
    .registers 7

    .line 1
    instance-of v0, p2, Lk4;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p2

    .line 6
    check-cast v0, Lk4;

    .line 7
    .line 8
    iget v1, v0, Lk4;->g:I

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
    iput v1, v0, Lk4;->g:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    new-instance v0, Lk4;

    .line 21
    .line 22
    invoke-direct {v0, p2}, Lg1;-><init>(Lf1;)V

    .line 23
    .line 24
    .line 25
    :goto_0
    iget-object p2, v0, Lk4;->f:Ljava/lang/Object;

    .line 26
    .line 27
    iget v1, v0, Lk4;->g:I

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
    iget-object p0, v0, Lk4;->e:Ljava/util/ArrayList;

    .line 35
    .line 36
    invoke-static {p2}, Lw5;->o(Ljava/lang/Object;)V

    .line 37
    .line 38
    .line 39
    return-object p0

    .line 40
    :cond_1
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 41
    .line 42
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 43
    .line 44
    .line 45
    const/4 p0, 0x0

    .line 46
    return-object p0

    .line 47
    :cond_2
    invoke-static {p2}, Lw5;->o(Ljava/lang/Object;)V

    .line 48
    .line 49
    .line 50
    new-instance p2, Lm2;

    .line 51
    .line 52
    invoke-direct {p2, p1, v2}, Lm2;-><init>(Ljava/io/Serializable;B)V

    .line 53
    .line 54
    .line 55
    iput-object p1, v0, Lk4;->e:Ljava/util/ArrayList;

    .line 56
    .line 57
    iput v2, v0, Lk4;->g:I

    .line 58
    .line 59
    invoke-virtual {p0, p2, v0}, Lp2;->b(Lj4;Lg1;)Ljava/lang/Object;

    .line 60
    .line 61
    .line 62
    move-result-object p0

    .line 63
    sget-object p2, Lx1;->b:Lx1;

    .line 64
    .line 65
    if-ne p0, p2, :cond_3

    .line 66
    .line 67
    return-object p2

    .line 68
    :cond_3
    return-object p1
.end method

.method public static final n(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    .line 1
    instance-of v0, p0, Lt5;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p0

    .line 6
    check-cast v0, Lt5;

    .line 7
    .line 8
    goto :goto_0

    .line 9
    :cond_0
    const/4 v0, 0x0

    .line 10
    :goto_0
    if-eqz v0, :cond_1

    .line 11
    .line 12
    iget-object p0, v0, Lt5;->a:Ls5;

    .line 13
    .line 14
    :cond_1
    return-object p0
.end method

.method public static final o(Ll1;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    const/4 v0, 0x0

    .line 2
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 3
    .line 4
    .line 5
    move-result-object v0

    .line 6
    if-nez p1, :cond_0

    .line 7
    .line 8
    sget-object p1, Ly8;->j:Lw0;

    .line 9
    .line 10
    invoke-interface {p0, v0, p1}, Ll1;->l(Ljava/lang/Object;Lg5;)Ljava/lang/Object;

    .line 11
    .line 12
    .line 13
    move-result-object p1

    .line 14
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 15
    .line 16
    .line 17
    :cond_0
    if-ne p1, v0, :cond_1

    .line 18
    .line 19
    sget-object p0, Ly8;->i:Lp2;

    .line 20
    .line 21
    return-object p0

    .line 22
    :cond_1
    instance-of v0, p1, Ljava/lang/Integer;

    .line 23
    .line 24
    if-eqz v0, :cond_2

    .line 25
    .line 26
    new-instance v0, Lu8;

    .line 27
    .line 28
    check-cast p1, Ljava/lang/Number;

    .line 29
    .line 30
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 31
    .line 32
    .line 33
    move-result p1

    .line 34
    invoke-direct {v0, p1, p0}, Lu8;-><init>(ILl1;)V

    .line 35
    .line 36
    .line 37
    sget-object p1, Ly8;->l:Lw0;

    .line 38
    .line 39
    invoke-interface {p0, v0, p1}, Ll1;->l(Ljava/lang/Object;Lg5;)Ljava/lang/Object;

    .line 40
    .line 41
    .line 42
    move-result-object p0

    .line 43
    return-object p0

    .line 44
    :cond_2
    check-cast p1, Lr1;

    .line 45
    .line 46
    invoke-virtual {p1, p0}, Lr1;->h(Ll1;)Ljava/lang/String;

    .line 47
    .line 48
    .line 49
    move-result-object p0

    .line 50
    return-object p0
.end method

.method public static final p(JLg5;Lg1;)Ljava/lang/Object;
    .registers 10

    .line 1
    instance-of v0, p3, Lx8;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p3

    .line 6
    check-cast v0, Lx8;

    .line 7
    .line 8
    iget v1, v0, Lx8;->g:I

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
    iput v1, v0, Lx8;->g:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    new-instance v0, Lx8;

    .line 21
    .line 22
    invoke-direct {v0, p3}, Lg1;-><init>(Lf1;)V

    .line 23
    .line 24
    .line 25
    :goto_0
    iget-object p3, v0, Lx8;->f:Ljava/lang/Object;

    .line 26
    .line 27
    iget v1, v0, Lx8;->g:I

    .line 28
    .line 29
    const/4 v2, 0x0

    .line 30
    const/4 v3, 0x1

    .line 31
    if-eqz v1, :cond_2

    .line 32
    .line 33
    if-ne v1, v3, :cond_1

    .line 34
    .line 35
    iget-object p0, v0, Lx8;->e:Lg7;

    .line 36
    .line 37
    :try_start_0
    invoke-static {p3}, Lw5;->o(Ljava/lang/Object;)V
    :try_end_0
    .catch Lv8; {:try_start_0 .. :try_end_0} :catch_0

    .line 38
    .line 39
    .line 40
    return-object p3

    .line 41
    :catch_0
    move-exception p1

    .line 42
    goto :goto_3

    .line 43
    :cond_1
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 44
    .line 45
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 46
    .line 47
    .line 48
    return-object v2

    .line 49
    :cond_2
    invoke-static {p3}, Lw5;->o(Ljava/lang/Object;)V

    .line 50
    .line 51
    .line 52
    const-wide/16 v4, 0x0

    .line 53
    .line 54
    cmp-long p3, p0, v4

    .line 55
    .line 56
    if-lez p3, :cond_4

    .line 57
    .line 58
    new-instance p3, Lg7;

    .line 59
    .line 60
    invoke-direct {p3}, Ljava/lang/Object;-><init>()V

    .line 61
    .line 62
    .line 63
    :try_start_1
    iput-object p3, v0, Lx8;->e:Lg7;

    .line 64
    .line 65
    iput v3, v0, Lx8;->g:I

    .line 66
    .line 67
    new-instance v1, Lw8;

    .line 68
    .line 69
    invoke-direct {v1, p0, p1, v0}, Lw8;-><init>(JLx8;)V

    .line 70
    .line 71
    .line 72
    iput-object v1, p3, Lg7;->b:Ljava/lang/Object;
    :try_end_1
    .catch Lv8; {:try_start_1 .. :try_end_1} :catch_2

    .line 73
    .line 74
    :try_start_2
    iget-object p0, v1, Lt7;->e:Lf1;

    .line 75
    .line 76
    invoke-interface {p0}, Lf1;->g()Ll1;

    .line 77
    .line 78
    .line 79
    move-result-object p0

    .line 80
    invoke-static {p0}, Ly8;->c(Ll1;)Lh3;

    .line 81
    .line 82
    .line 83
    move-result-object p0

    .line 84
    iget-short p1, v1, Lw8;->f:S

    .line 85
    .line 86
    int-to-long v4, p1

    .line 87
    iget-object p1, v1, Lc;->d:Ll1;

    .line 88
    .line 89
    invoke-interface {p0, v4, v5, v1, p1}, Lh3;->f(JLw8;Ll1;)Lo3;

    .line 90
    .line 91
    .line 92
    move-result-object p0

    .line 93
    new-instance p1, Lq3;

    .line 94
    .line 95
    invoke-direct {p1, p0}, Lq3;-><init>(Lo3;)V

    .line 96
    .line 97
    .line 98
    invoke-static {v1, v3, p1}, Ly7;->g(Lc6;ZLf6;)Lo3;

    .line 99
    .line 100
    .line 101
    const/4 p0, 0x0

    .line 102
    invoke-static {v1, p0, v1, p2}, Ly7;->j(Lt7;ZLt7;Lg5;)Ljava/lang/Object;

    .line 103
    .line 104
    .line 105
    move-result-object p0
    :try_end_2
    .catch Lv8; {:try_start_2 .. :try_end_2} :catch_1

    .line 106
    sget-object p1, Lx1;->b:Lx1;

    .line 107
    .line 108
    if-ne p0, p1, :cond_3

    .line 109
    .line 110
    return-object p1

    .line 111
    :cond_3
    return-object p0

    .line 112
    :goto_1
    move-object p1, p0

    .line 113
    goto :goto_2

    .line 114
    :catch_1
    move-exception p0

    .line 115
    goto :goto_1

    .line 116
    :goto_2
    move-object p0, p3

    .line 117
    goto :goto_3

    .line 118
    :catch_2
    move-exception p1

    .line 119
    goto :goto_2

    .line 120
    :goto_3
    iget-object p2, p1, Lv8;->b:Lw8;

    .line 121
    .line 122
    iget-object p0, p0, Lg7;->b:Ljava/lang/Object;

    .line 123
    .line 124
    if-ne p2, p0, :cond_5

    .line 125
    .line 126
    :cond_4
    return-object v2

    .line 127
    :cond_5
    throw p1
.end method

.method public static q(Lg5;Lc;Lc;)Ljava/lang/Object;
    .registers 5

    .line 1
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    iget-object v0, p2, Lc;->d:Ll1;

    .line 5
    .line 6
    sget-object v1, Lt3;->b:Lt3;

    .line 7
    .line 8
    if-ne v0, v1, :cond_0

    .line 9
    .line 10
    new-instance v0, Lx5;

    .line 11
    .line 12
    invoke-direct {v0, p2}, Lm;-><init>(Lf1;)V

    .line 13
    .line 14
    .line 15
    iget-object p2, p2, Lc;->d:Ll1;

    .line 16
    .line 17
    if-eq p2, v1, :cond_1

    .line 18
    .line 19
    new-instance p0, Ljava/lang/IllegalArgumentException;

    .line 20
    .line 21
    const-string p1, "Coroutines with restricted suspension must have EmptyCoroutineContext"

    .line 22
    .line 23
    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 24
    .line 25
    .line 26
    throw p0

    .line 27
    :cond_0
    new-instance v1, Ly5;

    .line 28
    .line 29
    invoke-direct {v1, p2, v0}, Lg1;-><init>(Lf1;Ll1;)V

    .line 30
    .line 31
    .line 32
    move-object v0, v1

    .line 33
    :cond_1
    const/4 p2, 0x2

    .line 34
    invoke-static {p2, p0}, Ly8;->a(ILjava/lang/Object;)V

    .line 35
    .line 36
    .line 37
    invoke-interface {p0, p1, v0}, Lg5;->c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 38
    .line 39
    .line 40
    move-result-object p0

    .line 41
    return-object p0
.end method
