.class public abstract Ly7;
.super Ljava/lang/Object;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# static fields
.field public static final a:Lp2;

.field public static final b:Lw6;

.field public static c:Lw6;


# direct methods
.method static synthetic constructor <clinit>()V
    .registers 3

    .line 1
    new-instance v0, Lp2;

    .line 2
    .line 3
    const-string v1, "CLOSED"

    .line 4
    .line 5
    const/4 v2, 0x3

    .line 6
    invoke-direct {v0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 7
    .line 8
    .line 9
    sput-object v0, Ly7;->a:Lp2;

    .line 10
    .line 11
    new-instance v0, Lw6;

    .line 12
    .line 13
    const/4 v1, 0x0

    .line 14
    invoke-direct {v0, v1, v1, v1}, Lw6;-><init>(Ljava/lang/reflect/Method;Ljava/lang/reflect/Method;Ljava/lang/reflect/Method;)V

    .line 15
    .line 16
    .line 17
    sput-object v0, Ly7;->b:Lw6;

    .line 18
    .line 19
    return-void
.end method

.method public static a(II)Ls;
    .registers 4

    .line 1
    const/4 v0, 0x1

    .line 2
    and-int/2addr p1, v0

    .line 3
    const/4 v1, 0x0

    .line 4
    if-eqz p1, :cond_0

    .line 5
    .line 6
    move p0, v1

    .line 7
    :cond_0
    const/4 p1, -0x2

    .line 8
    if-eq p0, p1, :cond_4

    .line 9
    .line 10
    const/4 p1, -0x1

    .line 11
    if-eq p0, p1, :cond_3

    .line 12
    .line 13
    if-eqz p0, :cond_2

    .line 14
    .line 15
    const p1, 0x7fffffff

    .line 16
    .line 17
    .line 18
    if-eq p0, p1, :cond_1

    .line 19
    .line 20
    new-instance p1, Ls;

    .line 21
    .line 22
    invoke-direct {p1, p0}, Ls;-><init>(I)V

    .line 23
    .line 24
    .line 25
    return-object p1

    .line 26
    :cond_1
    new-instance p0, Ls;

    .line 27
    .line 28
    invoke-direct {p0, p1}, Ls;-><init>(I)V

    .line 29
    .line 30
    .line 31
    return-object p0

    .line 32
    :cond_2
    new-instance p0, Ls;

    .line 33
    .line 34
    invoke-direct {p0, v1}, Ls;-><init>(I)V

    .line 35
    .line 36
    .line 37
    return-object p0

    .line 38
    :cond_3
    new-instance p0, Ld1;

    .line 39
    .line 40
    sget-object p1, Lp;->c:Lp;

    .line 41
    .line 42
    invoke-direct {p0, v0, p1}, Ld1;-><init>(ILp;)V

    .line 43
    .line 44
    .line 45
    return-object p0

    .line 46
    :cond_4
    new-instance p0, Ls;

    .line 47
    .line 48
    sget-object p1, Lc0;->a:Lb0;

    .line 49
    .line 50
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 51
    .line 52
    .line 53
    sget p1, Lb0;->b:I

    .line 54
    .line 55
    invoke-direct {p0, p1}, Ls;-><init>(I)V

    .line 56
    .line 57
    .line 58
    return-object p0
.end method

.method public static b(III)V
    .registers 6

    .line 1
    const-string v0, "fromIndex: "

    .line 2
    .line 3
    if-ltz p0, :cond_1

    .line 4
    .line 5
    if-gt p1, p2, :cond_1

    .line 6
    .line 7
    if-gt p0, p1, :cond_0

    .line 8
    .line 9
    return-void

    .line 10
    :cond_0
    new-instance p2, Ljava/lang/IllegalArgumentException;

    .line 11
    .line 12
    new-instance v1, Ljava/lang/StringBuilder;

    .line 13
    .line 14
    invoke-direct {v1, v0}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 15
    .line 16
    .line 17
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 18
    .line 19
    .line 20
    const-string p0, " > toIndex: "

    .line 21
    .line 22
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 23
    .line 24
    .line 25
    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 26
    .line 27
    .line 28
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 29
    .line 30
    .line 31
    move-result-object p0

    .line 32
    invoke-direct {p2, p0}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 33
    .line 34
    .line 35
    throw p2

    .line 36
    :cond_1
    new-instance v1, Ljava/lang/IndexOutOfBoundsException;

    .line 37
    .line 38
    new-instance v2, Ljava/lang/StringBuilder;

    .line 39
    .line 40
    invoke-direct {v2, v0}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 41
    .line 42
    .line 43
    invoke-virtual {v2, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 44
    .line 45
    .line 46
    const-string p0, ", toIndex: "

    .line 47
    .line 48
    invoke-virtual {v2, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 49
    .line 50
    .line 51
    invoke-virtual {v2, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 52
    .line 53
    .line 54
    const-string p0, ", size: "

    .line 55
    .line 56
    invoke-virtual {v2, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 57
    .line 58
    .line 59
    invoke-virtual {v2, p2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 60
    .line 61
    .line 62
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 63
    .line 64
    .line 65
    move-result-object p0

    .line 66
    invoke-direct {v1, p0}, Ljava/lang/IndexOutOfBoundsException;-><init>(Ljava/lang/String;)V

    .line 67
    .line 68
    .line 69
    throw v1
.end method

.method public static final c(Lj4;Ljava/lang/Object;Ljava/lang/Object;Lf1;)V
    .registers 8

    .line 1
    instance-of v0, p3, Ll4;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p3

    .line 6
    check-cast v0, Ll4;

    .line 7
    .line 8
    iget v1, v0, Ll4;->g:I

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
    iput v1, v0, Ll4;->g:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    new-instance v0, Ll4;

    .line 21
    .line 22
    invoke-direct {v0, p3}, Lg1;-><init>(Lf1;)V

    .line 23
    .line 24
    .line 25
    :goto_0
    iget-object p3, v0, Ll4;->f:Ljava/lang/Object;

    .line 26
    .line 27
    iget v1, v0, Ll4;->g:I

    .line 28
    .line 29
    const/4 v2, 0x1

    .line 30
    if-eqz v1, :cond_2

    .line 31
    .line 32
    if-eq v1, v2, :cond_1

    .line 33
    .line 34
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 35
    .line 36
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 37
    .line 38
    .line 39
    return-void

    .line 40
    :cond_1
    iget-object p2, v0, Ll4;->e:Ljava/lang/Object;

    .line 41
    .line 42
    invoke-static {p3}, Lw5;->o(Ljava/lang/Object;)V

    .line 43
    .line 44
    .line 45
    goto :goto_1

    .line 46
    :cond_2
    invoke-static {p3}, Lw5;->o(Ljava/lang/Object;)V

    .line 47
    .line 48
    .line 49
    iput-object p2, v0, Ll4;->e:Ljava/lang/Object;

    .line 50
    .line 51
    iput v2, v0, Ll4;->g:I

    .line 52
    .line 53
    invoke-interface {p0, p1, v0}, Lj4;->a(Ljava/lang/Object;Lf1;)Ljava/lang/Object;

    .line 54
    .line 55
    .line 56
    move-result-object p0

    .line 57
    sget-object p1, Lx1;->b:Lx1;

    .line 58
    .line 59
    if-ne p0, p1, :cond_3

    .line 60
    .line 61
    return-void

    .line 62
    :cond_3
    :goto_1
    new-instance p0, La;

    .line 63
    .line 64
    invoke-direct {p0, p2}, La;-><init>(Ljava/lang/Object;)V

    .line 65
    .line 66
    .line 67
    throw p0
.end method

.method public static final d(Ll1;)V
    .registers 2

    .line 1
    sget-object v0, Lh1;->d:Lh1;

    .line 2
    .line 3
    invoke-interface {p0, v0}, Ll1;->b(Lk1;)Lj1;

    .line 4
    .line 5
    .line 6
    move-result-object p0

    .line 7
    check-cast p0, Lc6;

    .line 8
    .line 9
    if-eqz p0, :cond_0

    .line 10
    .line 11
    invoke-interface {p0}, Lc6;->a()Z

    .line 12
    .line 13
    .line 14
    move-result v0

    .line 15
    if-nez v0, :cond_0

    .line 16
    .line 17
    invoke-interface {p0}, Lc6;->d()Ljava/util/concurrent/CancellationException;

    .line 18
    .line 19
    .line 20
    move-result-object p0

    .line 21
    throw p0

    .line 22
    :cond_0
    return-void
.end method

.method public static final e(JLf0;)Ljava/lang/Object;
    .registers 10

    .line 1
    sget-object v0, Lt;->i:Lt;

    .line 2
    .line 3
    :cond_0
    move-object v2, p2

    .line 4
    :goto_0
    iget-wide v3, v2, Lu7;->d:J

    .line 5
    .line 6
    cmp-long p2, v3, p0

    .line 7
    .line 8
    if-ltz p2, :cond_1

    .line 9
    .line 10
    invoke-virtual {v2}, Lu7;->d()Z

    .line 11
    .line 12
    .line 13
    move-result p2

    .line 14
    if-nez p2, :cond_1

    .line 15
    .line 16
    return-object v2

    .line 17
    :cond_1
    sget-object p2, Li;->a:Lsun/misc/Unsafe;

    .line 18
    .line 19
    sget-wide v5, Lc1;->a:J

    .line 20
    .line 21
    invoke-virtual {p2, v2, v5, v6}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 22
    .line 23
    .line 24
    move-result-object p2

    .line 25
    sget-object v1, Ly7;->a:Lp2;

    .line 26
    .line 27
    if-ne p2, v1, :cond_2

    .line 28
    .line 29
    return-object v1

    .line 30
    :cond_2
    check-cast p2, Lc1;

    .line 31
    .line 32
    check-cast p2, Lu7;

    .line 33
    .line 34
    if-nez p2, :cond_0

    .line 35
    .line 36
    const-wide/16 v5, 0x1

    .line 37
    .line 38
    add-long/2addr v3, v5

    .line 39
    invoke-static {v3, v4}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;

    .line 40
    .line 41
    .line 42
    move-result-object p2

    .line 43
    invoke-virtual {v0, p2, v2}, Lt;->c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 44
    .line 45
    .line 46
    move-result-object p2

    .line 47
    move-object v6, p2

    .line 48
    check-cast v6, Lu7;

    .line 49
    .line 50
    :cond_3
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 51
    .line 52
    sget-wide v3, Lc1;->a:J

    .line 53
    .line 54
    const/4 v5, 0x0

    .line 55
    invoke-virtual/range {v1 .. v6}, Lsun/misc/Unsafe;->compareAndSwapObject(Ljava/lang/Object;JLjava/lang/Object;Ljava/lang/Object;)Z

    .line 56
    .line 57
    .line 58
    move-result p2

    .line 59
    if-eqz p2, :cond_5

    .line 60
    .line 61
    invoke-virtual {v2}, Lu7;->d()Z

    .line 62
    .line 63
    .line 64
    move-result p2

    .line 65
    if-eqz p2, :cond_4

    .line 66
    .line 67
    invoke-virtual {v2}, Lc1;->e()V

    .line 68
    .line 69
    .line 70
    :cond_4
    move-object v2, v6

    .line 71
    goto :goto_0

    .line 72
    :cond_5
    invoke-virtual {v1, v2, v3, v4}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 73
    .line 74
    .line 75
    move-result-object p2

    .line 76
    if-eqz p2, :cond_3

    .line 77
    .line 78
    goto :goto_0
.end method

.method public static final f(Ll1;Ljava/lang/Throwable;)V
    .registers 5

    .line 1
    instance-of v0, p1, Lj3;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    check-cast p1, Lj3;

    .line 6
    .line 7
    iget-object p1, p1, Lj3;->b:Ljava/lang/Throwable;

    .line 8
    .line 9
    :cond_0
    :try_start_0
    sget-object v0, Lh1;->c:Lh1;

    .line 10
    .line 11
    invoke-interface {p0, v0}, Ll1;->b(Lk1;)Lj1;

    .line 12
    .line 13
    .line 14
    move-result-object v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 15
    if-nez v0, :cond_1

    .line 16
    .line 17
    invoke-static {p0, p1}, Ly8;->f(Ll1;Ljava/lang/Throwable;)V

    .line 18
    .line 19
    .line 20
    return-void

    .line 21
    :cond_1
    :try_start_1
    new-instance v0, Ljava/lang/ClassCastException;

    .line 22
    .line 23
    invoke-direct {v0}, Ljava/lang/ClassCastException;-><init>()V

    .line 24
    .line 25
    .line 26
    throw v0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 27
    :catchall_0
    move-exception v0

    .line 28
    if-eq p1, v0, :cond_2

    .line 29
    .line 30
    new-instance v1, Ljava/lang/RuntimeException;

    .line 31
    .line 32
    const-string v2, "Exception while trying to handle coroutine exception"

    .line 33
    .line 34
    invoke-direct {v1, v2, v0}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V

    .line 35
    .line 36
    .line 37
    invoke-static {v1, p1}, Lc3;->a(Ljava/lang/Throwable;Ljava/lang/Throwable;)V

    .line 38
    .line 39
    .line 40
    move-object p1, v1

    .line 41
    :cond_2
    invoke-static {p0, p1}, Ly8;->f(Ll1;Ljava/lang/Throwable;)V

    .line 42
    .line 43
    .line 44
    return-void
.end method

.method public static final g(Lc6;ZLf6;)Lo3;
    .registers 11

    .line 1
    instance-of v0, p0, Lj6;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    check-cast p0, Lj6;

    .line 6
    .line 7
    invoke-virtual {p0, p1, p2}, Lj6;->F(ZLf6;)Lo3;

    .line 8
    .line 9
    .line 10
    move-result-object p0

    .line 11
    return-object p0

    .line 12
    :cond_0
    invoke-virtual {p2}, Lf6;->m()Z

    .line 13
    .line 14
    .line 15
    move-result v0

    .line 16
    new-instance v1, Le6;

    .line 17
    .line 18
    const-string v6, "invoke(Ljava/lang/Throwable;)V"

    .line 19
    .line 20
    const/4 v7, 0x0

    .line 21
    const/4 v2, 0x1

    .line 22
    const-class v4, Lf6;

    .line 23
    .line 24
    const-string v5, "invoke"

    .line 25
    .line 26
    move-object v3, p2

    .line 27
    invoke-direct/range {v1 .. v7}, Lp5;-><init>(ILjava/lang/Object;Ljava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    .line 28
    .line 29
    .line 30
    invoke-interface {p0, v0, p1, v1}, Lc6;->c(ZZLe6;)Lo3;

    .line 31
    .line 32
    .line 33
    move-result-object p0

    .line 34
    return-object p0
.end method

.method public static h(Ll1;Ll1;)Ll1;
    .registers 4

    .line 1
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    sget-object v0, Lt3;->b:Lt3;

    .line 5
    .line 6
    if-ne p1, v0, :cond_0

    .line 7
    .line 8
    return-object p0

    .line 9
    :cond_0
    new-instance v0, Lw0;

    .line 10
    .line 11
    const/4 v1, 0x1

    .line 12
    invoke-direct {v0, v1}, Lw0;-><init>(B)V

    .line 13
    .line 14
    .line 15
    invoke-interface {p1, p0, v0}, Ll1;->l(Ljava/lang/Object;Lg5;)Ljava/lang/Object;

    .line 16
    .line 17
    .line 18
    move-result-object p0

    .line 19
    check-cast p0, Ll1;

    .line 20
    .line 21
    return-object p0
.end method

.method public static final i(Lz;Lf1;Z)V
    .registers 5

    .line 1
    invoke-virtual {p0}, Lm3;->i()Ljava/lang/Object;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    invoke-virtual {p0, v0}, Lz;->d(Ljava/lang/Object;)Ljava/lang/Throwable;

    .line 6
    .line 7
    .line 8
    move-result-object v1

    .line 9
    if-eqz v1, :cond_0

    .line 10
    .line 11
    new-instance p0, Ll7;

    .line 12
    .line 13
    invoke-direct {p0, v1}, Ll7;-><init>(Ljava/lang/Throwable;)V

    .line 14
    .line 15
    .line 16
    goto :goto_0

    .line 17
    :cond_0
    invoke-virtual {p0, v0}, Lz;->e(Ljava/lang/Object;)Ljava/lang/Object;

    .line 18
    .line 19
    .line 20
    move-result-object p0

    .line 21
    :goto_0
    if-eqz p2, :cond_5

    .line 22
    .line 23
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 24
    .line 25
    .line 26
    check-cast p1, Lk3;

    .line 27
    .line 28
    iget-object p2, p1, Lk3;->e:Lg1;

    .line 29
    .line 30
    iget-object p1, p1, Lk3;->g:Ljava/lang/Object;

    .line 31
    .line 32
    invoke-interface {p2}, Lf1;->g()Ll1;

    .line 33
    .line 34
    .line 35
    move-result-object v0

    .line 36
    invoke-static {v0, p1}, Ly8;->o(Ll1;Ljava/lang/Object;)Ljava/lang/Object;

    .line 37
    .line 38
    .line 39
    move-result-object p1

    .line 40
    sget-object v1, Ly8;->i:Lp2;

    .line 41
    .line 42
    if-eq p1, v1, :cond_1

    .line 43
    .line 44
    invoke-static {p2, v0, p1}, Lw5;->q(Lf1;Ll1;Ljava/lang/Object;)La9;

    .line 45
    .line 46
    .line 47
    move-result-object v1

    .line 48
    goto :goto_1

    .line 49
    :cond_1
    const/4 v1, 0x0

    .line 50
    :goto_1
    :try_start_0
    invoke-virtual {p2, p0}, Lm;->j(Ljava/lang/Object;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 51
    .line 52
    .line 53
    if-eqz v1, :cond_2

    .line 54
    .line 55
    invoke-virtual {v1}, La9;->X()Z

    .line 56
    .line 57
    .line 58
    move-result p0

    .line 59
    if-nez p0, :cond_2

    .line 60
    .line 61
    return-void

    .line 62
    :cond_2
    invoke-static {v0, p1}, Ly8;->j(Ll1;Ljava/lang/Object;)V

    .line 63
    .line 64
    .line 65
    return-void

    .line 66
    :catchall_0
    move-exception p0

    .line 67
    if-eqz v1, :cond_3

    .line 68
    .line 69
    invoke-virtual {v1}, La9;->X()Z

    .line 70
    .line 71
    .line 72
    move-result p2

    .line 73
    if-eqz p2, :cond_4

    .line 74
    .line 75
    :cond_3
    invoke-static {v0, p1}, Ly8;->j(Ll1;Ljava/lang/Object;)V

    .line 76
    .line 77
    .line 78
    :cond_4
    throw p0

    .line 79
    :cond_5
    invoke-interface {p1, p0}, Lf1;->j(Ljava/lang/Object;)V

    .line 80
    .line 81
    .line 82
    return-void
.end method

.method public static final j(Lt7;ZLt7;Lg5;)Ljava/lang/Object;
    .registers 8

    .line 1
    iget-object v0, p0, Lt7;->e:Lf1;

    .line 2
    .line 3
    sget-object v1, Ly8;->c:Lp2;

    .line 4
    .line 5
    const/4 v2, 0x0

    .line 6
    if-nez p3, :cond_0

    .line 7
    .line 8
    :try_start_0
    invoke-static {p3, p2, p0}, Ly8;->q(Lg5;Lc;Lc;)Ljava/lang/Object;

    .line 9
    .line 10
    .line 11
    move-result-object p2

    .line 12
    goto :goto_0

    .line 13
    :cond_0
    const/4 v3, 0x2

    .line 14
    invoke-static {v3, p3}, Ly8;->a(ILjava/lang/Object;)V

    .line 15
    .line 16
    .line 17
    invoke-interface {p3, p2, p0}, Lg5;->c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 18
    .line 19
    .line 20
    move-result-object p2
    :try_end_0
    .catch Lj3; {:try_start_0 .. :try_end_0} :catch_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 21
    goto :goto_0

    .line 22
    :catchall_0
    move-exception p2

    .line 23
    new-instance p3, La1;

    .line 24
    .line 25
    invoke-direct {p3, p2, v2}, La1;-><init>(Ljava/lang/Throwable;Z)V

    .line 26
    .line 27
    .line 28
    move-object p2, p3

    .line 29
    :goto_0
    sget-object p3, Lx1;->b:Lx1;

    .line 30
    .line 31
    if-eq p2, p3, :cond_1

    .line 32
    .line 33
    invoke-virtual {p0, p2}, Lj6;->H(Ljava/lang/Object;)Ljava/lang/Object;

    .line 34
    .line 35
    .line 36
    move-result-object v2

    .line 37
    if-ne v2, v1, :cond_2

    .line 38
    .line 39
    :cond_1
    return-object p3

    .line 40
    :cond_2
    invoke-virtual {p0}, Lt7;->W()V

    .line 41
    .line 42
    .line 43
    instance-of p3, v2, La1;

    .line 44
    .line 45
    if-eqz p3, :cond_6

    .line 46
    .line 47
    if-nez p1, :cond_4

    .line 48
    .line 49
    move-object p1, v2

    .line 50
    check-cast p1, La1;

    .line 51
    .line 52
    iget-object p1, p1, La1;->a:Ljava/lang/Throwable;

    .line 53
    .line 54
    instance-of p3, p1, Lv8;

    .line 55
    .line 56
    if-eqz p3, :cond_4

    .line 57
    .line 58
    check-cast p1, Lv8;

    .line 59
    .line 60
    iget-object p1, p1, Lv8;->b:Lw8;

    .line 61
    .line 62
    if-ne p1, p0, :cond_4

    .line 63
    .line 64
    instance-of p0, p2, La1;

    .line 65
    .line 66
    if-eqz p0, :cond_7

    .line 67
    .line 68
    check-cast p2, La1;

    .line 69
    .line 70
    iget-object p0, p2, La1;->a:Ljava/lang/Throwable;

    .line 71
    .line 72
    sget-boolean p1, La3;->b:Z

    .line 73
    .line 74
    if-eqz p1, :cond_3

    .line 75
    .line 76
    instance-of p1, v0, Ly1;

    .line 77
    .line 78
    if-eqz p1, :cond_3

    .line 79
    .line 80
    check-cast v0, Ly1;

    .line 81
    .line 82
    invoke-static {p0, v0}, Lb8;->a(Ljava/lang/Throwable;Ly1;)Ljava/lang/Throwable;

    .line 83
    .line 84
    .line 85
    move-result-object p0

    .line 86
    :cond_3
    throw p0

    .line 87
    :cond_4
    check-cast v2, La1;

    .line 88
    .line 89
    iget-object p0, v2, La1;->a:Ljava/lang/Throwable;

    .line 90
    .line 91
    sget-boolean p1, La3;->b:Z

    .line 92
    .line 93
    if-eqz p1, :cond_5

    .line 94
    .line 95
    instance-of p1, v0, Ly1;

    .line 96
    .line 97
    if-eqz p1, :cond_5

    .line 98
    .line 99
    check-cast v0, Ly1;

    .line 100
    .line 101
    invoke-static {p0, v0}, Lb8;->a(Ljava/lang/Throwable;Ly1;)Ljava/lang/Throwable;

    .line 102
    .line 103
    .line 104
    move-result-object p0

    .line 105
    :cond_5
    throw p0

    .line 106
    :cond_6
    invoke-static {v2}, Ly8;->n(Ljava/lang/Object;)Ljava/lang/Object;

    .line 107
    .line 108
    .line 109
    move-result-object p2

    .line 110
    :cond_7
    return-object p2

    .line 111
    :catch_0
    move-exception p1

    .line 112
    new-instance p2, La1;

    .line 113
    .line 114
    iget-object p1, p1, Lj3;->b:Ljava/lang/Throwable;

    .line 115
    .line 116
    invoke-direct {p2, p1, v2}, La1;-><init>(Ljava/lang/Throwable;Z)V

    .line 117
    .line 118
    .line 119
    :cond_8
    invoke-virtual {p0}, Lj6;->C()Ljava/lang/Object;

    .line 120
    .line 121
    .line 122
    move-result-object p3

    .line 123
    invoke-virtual {p0, p3, p2}, Lj6;->R(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 124
    .line 125
    .line 126
    move-result-object p3

    .line 127
    sget-object v2, Ly8;->b:Lp2;

    .line 128
    .line 129
    if-eq p3, v2, :cond_9

    .line 130
    .line 131
    if-eq p3, v1, :cond_9

    .line 132
    .line 133
    sget-object v2, Ly8;->d:Lp2;

    .line 134
    .line 135
    if-eq p3, v2, :cond_8

    .line 136
    .line 137
    invoke-virtual {p0, p3}, Lt7;->s(Ljava/lang/Object;)V

    .line 138
    .line 139
    .line 140
    :cond_9
    sget-boolean p0, La3;->b:Z

    .line 141
    .line 142
    if-eqz p0, :cond_a

    .line 143
    .line 144
    instance-of p0, v0, Ly1;

    .line 145
    .line 146
    if-eqz p0, :cond_a

    .line 147
    .line 148
    check-cast v0, Ly1;

    .line 149
    .line 150
    invoke-static {p1, v0}, Lb8;->a(Ljava/lang/Throwable;Ly1;)Ljava/lang/Throwable;

    .line 151
    .line 152
    .line 153
    move-result-object p1

    .line 154
    :cond_a
    throw p1
.end method
