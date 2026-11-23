.class public Ly3;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# static fields
.field public static final l:[I


# instance fields
.field public a:Lm6;

.field public b:I

.field public c:Z

.field public d:I

.field public final e:Ls1;

.field public final f:Ls1;

.field public g:Ljava/util/ArrayList;

.field public h:Lm6;

.field public i:[I

.field public j:I

.field public k:Z


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 1
    const/4 v0, 0x0

    .line 2
    new-array v0, v0, [I

    .line 3
    .line 4
    sput-object v0, Ly3;->l:[I

    .line 5
    .line 6
    return-void
.end method

.method public constructor <init>(ILm6;Ls1;Ls1;)V
    .registers 11

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p2, p0, Ly3;->a:Lm6;

    .line 5
    .line 6
    iput p1, p0, Ly3;->b:I

    .line 7
    .line 8
    if-eqz p1, :cond_3

    .line 9
    .line 10
    sget-object v0, Lo6;->a:Lk3;

    .line 11
    .line 12
    iget v0, p2, Lm6;->c:I

    .line 13
    .line 14
    iget-object v1, p2, Lm6;->d:[I

    .line 15
    .line 16
    if-eqz v1, :cond_0

    .line 17
    .line 18
    const/4 p1, 0x0

    .line 19
    aget p1, v1, p1

    .line 20
    .line 21
    goto :goto_1

    .line 22
    :cond_0
    iget-wide v1, p2, Lm6;->b:J

    .line 23
    .line 24
    const-wide/16 v3, 0x0

    .line 25
    .line 26
    cmp-long v5, v1, v3

    .line 27
    .line 28
    if-eqz v5, :cond_1

    .line 29
    .line 30
    invoke-static {v1, v2}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 31
    .line 32
    .line 33
    move-result p1

    .line 34
    :goto_0
    add-int/2addr p1, v0

    .line 35
    goto :goto_1

    .line 36
    :cond_1
    iget-wide v1, p2, Lm6;->a:J

    .line 37
    .line 38
    cmp-long p2, v1, v3

    .line 39
    .line 40
    if-eqz p2, :cond_2

    .line 41
    .line 42
    add-int/lit8 v0, v0, 0x40

    .line 43
    .line 44
    invoke-static {v1, v2}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 45
    .line 46
    .line 47
    move-result p1

    .line 48
    goto :goto_0

    .line 49
    :cond_2
    :goto_1
    sget-object p2, Lo6;->b:Ljava/lang/Object;

    .line 50
    .line 51
    monitor-enter p2

    .line 52
    :try_start_0
    sget-object v0, Lo6;->e:Lk6;

    .line 53
    .line 54
    invoke-virtual {v0, p1}, Lk6;->a(I)I

    .line 55
    .line 56
    .line 57
    move-result p1
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 58
    monitor-exit p2

    .line 59
    goto :goto_2

    .line 60
    :catchall_0
    move-exception p0

    .line 61
    monitor-exit p2

    .line 62
    throw p0

    .line 63
    :cond_3
    const/4 p1, -0x1

    .line 64
    :goto_2
    iput p1, p0, Ly3;->d:I

    .line 65
    .line 66
    iput-object p3, p0, Ly3;->e:Ls1;

    .line 67
    .line 68
    iput-object p4, p0, Ly3;->f:Ls1;

    .line 69
    .line 70
    sget-object p1, Lm6;->e:Lm6;

    .line 71
    .line 72
    iput-object p1, p0, Ly3;->h:Lm6;

    .line 73
    .line 74
    sget-object p1, Ly3;->l:[I

    .line 75
    .line 76
    iput-object p1, p0, Ly3;->i:[I

    .line 77
    .line 78
    const/4 p1, 0x1

    .line 79
    iput p1, p0, Ly3;->j:I

    .line 80
    .line 81
    return-void
.end method


# virtual methods
.method public final a()V
    .registers 5

    .line 1
    iget v0, p0, Ly3;->b:I

    .line 2
    .line 3
    invoke-virtual {p0, v0}, Ly3;->g(I)V

    .line 4
    .line 5
    .line 6
    iget-boolean v0, p0, Ly3;->k:Z

    .line 7
    .line 8
    if-nez v0, :cond_1

    .line 9
    .line 10
    iget-boolean v0, p0, Ly3;->c:Z

    .line 11
    .line 12
    if-nez v0, :cond_1

    .line 13
    .line 14
    iget v0, p0, Ly3;->b:I

    .line 15
    .line 16
    sget-object v1, Lo6;->b:Ljava/lang/Object;

    .line 17
    .line 18
    monitor-enter v1

    .line 19
    :try_start_0
    sget v2, Lo6;->d:I

    .line 20
    .line 21
    add-int/lit8 v3, v2, 0x1

    .line 22
    .line 23
    sput v3, Lo6;->d:I

    .line 24
    .line 25
    iput v2, p0, Ly3;->b:I

    .line 26
    .line 27
    sget-object v3, Lo6;->c:Lm6;

    .line 28
    .line 29
    invoke-virtual {v3, v2}, Lm6;->e(I)Lm6;

    .line 30
    .line 31
    .line 32
    move-result-object v2

    .line 33
    sput-object v2, Lo6;->c:Lm6;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 34
    .line 35
    monitor-exit v1

    .line 36
    iget-object v1, p0, Ly3;->a:Lm6;

    .line 37
    .line 38
    add-int/lit8 v0, v0, 0x1

    .line 39
    .line 40
    iget v2, p0, Ly3;->b:I

    .line 41
    .line 42
    :goto_0
    if-ge v0, v2, :cond_0

    .line 43
    .line 44
    invoke-virtual {v1, v0}, Lm6;->e(I)Lm6;

    .line 45
    .line 46
    .line 47
    move-result-object v1

    .line 48
    add-int/lit8 v0, v0, 0x1

    .line 49
    .line 50
    goto :goto_0

    .line 51
    :cond_0
    iput-object v1, p0, Ly3;->a:Lm6;

    .line 52
    .line 53
    return-void

    .line 54
    :catchall_0
    move-exception p0

    .line 55
    monitor-exit v1

    .line 56
    throw p0

    .line 57
    :cond_1
    return-void
.end method

.method public b()Lk7;
    .registers 6

    .line 1
    sget-object v0, Lo6;->b:Ljava/lang/Object;

    .line 2
    .line 3
    monitor-enter v0

    .line 4
    :try_start_0
    invoke-static {p0}, Lo6;->i(Ly3;)V

    .line 5
    .line 6
    .line 7
    sget-object v1, Lo6;->c:Lm6;

    .line 8
    .line 9
    iget v2, p0, Ly3;->b:I

    .line 10
    .line 11
    invoke-virtual {v1, v2}, Lm6;->b(I)Lm6;

    .line 12
    .line 13
    .line 14
    move-result-object v1

    .line 15
    iget-object v2, p0, Ly3;->h:Lm6;

    .line 16
    .line 17
    invoke-virtual {v1, v2}, Lm6;->a(Lm6;)Lm6;

    .line 18
    .line 19
    .line 20
    move-result-object v1

    .line 21
    sput-object v1, Lo6;->c:Lm6;

    .line 22
    .line 23
    sget-object v1, Lo6;->h:Ljava/util/concurrent/atomic/AtomicReference;

    .line 24
    .line 25
    invoke-virtual {v1}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    .line 26
    .line 27
    .line 28
    move-result-object v1

    .line 29
    check-cast v1, La2;

    .line 30
    .line 31
    sget-object v2, Ln6;->d:Ln6;

    .line 32
    .line 33
    invoke-static {v1, v2}, Lo6;->h(Ly3;Ls1;)Ljava/lang/Object;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 34
    .line 35
    .line 36
    monitor-exit v0

    .line 37
    const/4 v1, 0x1

    .line 38
    iput-boolean v1, p0, Ly3;->k:Z

    .line 39
    .line 40
    monitor-enter v0

    .line 41
    :try_start_1
    iget-object v1, p0, Ly3;->i:[I

    .line 42
    .line 43
    array-length v1, v1

    .line 44
    const/4 v2, 0x0

    .line 45
    move v3, v2

    .line 46
    :goto_0
    if-ge v3, v1, :cond_0

    .line 47
    .line 48
    iget-object v4, p0, Ly3;->i:[I

    .line 49
    .line 50
    aget v4, v4, v3

    .line 51
    .line 52
    invoke-static {v4}, Lo6;->g(I)V

    .line 53
    .line 54
    .line 55
    add-int/lit8 v3, v3, 0x1

    .line 56
    .line 57
    goto :goto_0

    .line 58
    :cond_0
    iget v1, p0, Ly3;->d:I

    .line 59
    .line 60
    if-ltz v1, :cond_1

    .line 61
    .line 62
    invoke-static {v1}, Lo6;->g(I)V

    .line 63
    .line 64
    .line 65
    const/4 v1, -0x1

    .line 66
    iput v1, p0, Ly3;->d:I

    .line 67
    .line 68
    :cond_1
    invoke-static {}, Lo6;->b()V

    .line 69
    .line 70
    .line 71
    iget-object v1, p0, Ly3;->g:Ljava/util/ArrayList;

    .line 72
    .line 73
    if-eqz v1, :cond_2

    .line 74
    .line 75
    invoke-interface {v1}, Ljava/util/List;->size()I

    .line 76
    .line 77
    .line 78
    move-result v3

    .line 79
    :goto_1
    if-ge v2, v3, :cond_2

    .line 80
    .line 81
    invoke-interface {v1, v2}, Ljava/util/List;->get(I)Ljava/lang/Object;

    .line 82
    .line 83
    .line 84
    move-result-object v4

    .line 85
    check-cast v4, Lc5;

    .line 86
    .line 87
    invoke-static {v4}, Lo6;->e(Lc5;)V

    .line 88
    .line 89
    .line 90
    add-int/lit8 v2, v2, 0x1

    .line 91
    .line 92
    goto :goto_1

    .line 93
    :cond_2
    const/4 v1, 0x0

    .line 94
    iput-object v1, p0, Ly3;->g:Ljava/util/ArrayList;
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 95
    .line 96
    monitor-exit v0

    .line 97
    sget-object p0, Lj6;->c:Lj6;

    .line 98
    .line 99
    return-object p0

    .line 100
    :catchall_0
    move-exception p0

    .line 101
    monitor-exit v0

    .line 102
    throw p0

    .line 103
    :catchall_1
    move-exception p0

    .line 104
    monitor-exit v0

    .line 105
    throw p0
.end method

.method public c()V
    .registers 3

    .line 1
    iget-boolean v0, p0, Ly3;->c:Z

    .line 2
    .line 3
    if-nez v0, :cond_1

    .line 4
    .line 5
    const/4 v0, 0x1

    .line 6
    iput-boolean v0, p0, Ly3;->c:Z

    .line 7
    .line 8
    sget-object v0, Lo6;->b:Ljava/lang/Object;

    .line 9
    .line 10
    monitor-enter v0

    .line 11
    :try_start_0
    iget v1, p0, Ly3;->d:I

    .line 12
    .line 13
    if-ltz v1, :cond_0

    .line 14
    .line 15
    invoke-static {v1}, Lo6;->g(I)V

    .line 16
    .line 17
    .line 18
    const/4 v1, -0x1

    .line 19
    iput v1, p0, Ly3;->d:I
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 20
    .line 21
    :cond_0
    monitor-exit v0

    .line 22
    invoke-virtual {p0}, Ly3;->e()V

    .line 23
    .line 24
    .line 25
    return-void

    .line 26
    :catchall_0
    move-exception p0

    .line 27
    monitor-exit v0

    .line 28
    throw p0

    .line 29
    :cond_1
    return-void
.end method

.method public d()V
    .registers 2

    .line 1
    iget v0, p0, Ly3;->j:I

    .line 2
    .line 3
    add-int/lit8 v0, v0, 0x1

    .line 4
    .line 5
    iput v0, p0, Ly3;->j:I

    .line 6
    .line 7
    return-void
.end method

.method public e()V
    .registers 6

    .line 1
    iget v0, p0, Ly3;->j:I

    .line 2
    .line 3
    if-lez v0, :cond_3

    .line 4
    .line 5
    const/4 v1, -0x1

    .line 6
    add-int/2addr v0, v1

    .line 7
    iput v0, p0, Ly3;->j:I

    .line 8
    .line 9
    if-nez v0, :cond_2

    .line 10
    .line 11
    iget-boolean v0, p0, Ly3;->k:Z

    .line 12
    .line 13
    if-nez v0, :cond_2

    .line 14
    .line 15
    sget-object v0, Lo6;->b:Ljava/lang/Object;

    .line 16
    .line 17
    monitor-enter v0

    .line 18
    :try_start_0
    sget-object v2, Lo6;->c:Lm6;

    .line 19
    .line 20
    iget v3, p0, Ly3;->b:I

    .line 21
    .line 22
    invoke-virtual {v2, v3}, Lm6;->b(I)Lm6;

    .line 23
    .line 24
    .line 25
    move-result-object v2

    .line 26
    iget-object v3, p0, Ly3;->h:Lm6;

    .line 27
    .line 28
    invoke-virtual {v2, v3}, Lm6;->a(Lm6;)Lm6;

    .line 29
    .line 30
    .line 31
    move-result-object v2

    .line 32
    sput-object v2, Lo6;->c:Lm6;

    .line 33
    .line 34
    iget-object v2, p0, Ly3;->i:[I

    .line 35
    .line 36
    array-length v2, v2

    .line 37
    const/4 v3, 0x0

    .line 38
    :goto_0
    if-ge v3, v2, :cond_0

    .line 39
    .line 40
    iget-object v4, p0, Ly3;->i:[I

    .line 41
    .line 42
    aget v4, v4, v3

    .line 43
    .line 44
    invoke-static {v4}, Lo6;->g(I)V

    .line 45
    .line 46
    .line 47
    add-int/lit8 v3, v3, 0x1

    .line 48
    .line 49
    goto :goto_0

    .line 50
    :cond_0
    iget v2, p0, Ly3;->d:I

    .line 51
    .line 52
    if-ltz v2, :cond_1

    .line 53
    .line 54
    invoke-static {v2}, Lo6;->g(I)V

    .line 55
    .line 56
    .line 57
    iput v1, p0, Ly3;->d:I
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 58
    .line 59
    :cond_1
    monitor-exit v0

    .line 60
    return-void

    .line 61
    :catchall_0
    move-exception p0

    .line 62
    monitor-exit v0

    .line 63
    throw p0

    .line 64
    :cond_2
    return-void

    .line 65
    :cond_3
    const-string p0, "no pending nested snapshots"

    .line 66
    .line 67
    invoke-static {p0}, Lf;->o(Ljava/lang/String;)V

    .line 68
    .line 69
    .line 70
    const/4 p0, 0x0

    .line 71
    throw p0
.end method

.method public f()V
    .registers 2

    .line 1
    iget-boolean v0, p0, Ly3;->k:Z

    .line 2
    .line 3
    if-nez v0, :cond_0

    .line 4
    .line 5
    iget-boolean v0, p0, Ly3;->c:Z

    .line 6
    .line 7
    if-nez v0, :cond_0

    .line 8
    .line 9
    invoke-virtual {p0}, Ly3;->a()V

    .line 10
    .line 11
    .line 12
    :cond_0
    return-void
.end method

.method public final g(I)V
    .registers 4

    .line 1
    sget-object v0, Lo6;->b:Ljava/lang/Object;

    .line 2
    .line 3
    monitor-enter v0

    .line 4
    :try_start_0
    iget-object v1, p0, Ly3;->h:Lm6;

    .line 5
    .line 6
    invoke-virtual {v1, p1}, Lm6;->e(I)Lm6;

    .line 7
    .line 8
    .line 9
    move-result-object p1

    .line 10
    iput-object p1, p0, Ly3;->h:Lm6;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 11
    .line 12
    monitor-exit v0

    .line 13
    return-void

    .line 14
    :catchall_0
    move-exception p0

    .line 15
    monitor-exit v0

    .line 16
    throw p0
.end method

.method public h(Lr5;Lr5;)Ly3;
    .registers 13

    .line 1
    iget-boolean v0, p0, Ly3;->c:Z

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    if-nez v0, :cond_6

    .line 5
    .line 6
    iget-boolean v0, p0, Ly3;->k:Z

    .line 7
    .line 8
    if-eqz v0, :cond_0

    .line 9
    .line 10
    iget v0, p0, Ly3;->d:I

    .line 11
    .line 12
    if-gez v0, :cond_0

    .line 13
    .line 14
    const-string p0, "Unsupported operation on a disposed or applied snapshot"

    .line 15
    .line 16
    invoke-static {p0}, Lf;->p(Ljava/lang/String;)V

    .line 17
    .line 18
    .line 19
    throw v1

    .line 20
    :cond_0
    iget v0, p0, Ly3;->b:I

    .line 21
    .line 22
    invoke-virtual {p0, v0}, Ly3;->g(I)V

    .line 23
    .line 24
    .line 25
    sget-object v1, Lo6;->b:Ljava/lang/Object;

    .line 26
    .line 27
    monitor-enter v1

    .line 28
    :try_start_0
    sget v3, Lo6;->d:I

    .line 29
    .line 30
    add-int/lit8 v0, v3, 0x1

    .line 31
    .line 32
    sput v0, Lo6;->d:I

    .line 33
    .line 34
    sget-object v0, Lo6;->c:Lm6;

    .line 35
    .line 36
    invoke-virtual {v0, v3}, Lm6;->e(I)Lm6;

    .line 37
    .line 38
    .line 39
    move-result-object v0

    .line 40
    sput-object v0, Lo6;->c:Lm6;

    .line 41
    .line 42
    iget-object v0, p0, Ly3;->a:Lm6;

    .line 43
    .line 44
    invoke-virtual {v0, v3}, Lm6;->e(I)Lm6;

    .line 45
    .line 46
    .line 47
    move-result-object v2

    .line 48
    iput-object v2, p0, Ly3;->a:Lm6;

    .line 49
    .line 50
    new-instance v2, La4;

    .line 51
    .line 52
    iget v4, p0, Ly3;->b:I

    .line 53
    .line 54
    const/4 v8, 0x1

    .line 55
    add-int/2addr v4, v8

    .line 56
    move v9, v4

    .line 57
    move-object v4, v0

    .line 58
    move v0, v9

    .line 59
    :goto_0
    if-ge v0, v3, :cond_1

    .line 60
    .line 61
    invoke-virtual {v4, v0}, Lm6;->e(I)Lm6;

    .line 62
    .line 63
    .line 64
    move-result-object v4

    .line 65
    add-int/lit8 v0, v0, 0x1

    .line 66
    .line 67
    goto :goto_0

    .line 68
    :cond_1
    iget-object v0, p0, Ly3;->e:Ls1;

    .line 69
    .line 70
    if-eqz v0, :cond_2

    .line 71
    .line 72
    if-eq p1, v0, :cond_2

    .line 73
    .line 74
    new-instance v5, Lz1;

    .line 75
    .line 76
    invoke-direct {v5, p1, v0, v8}, Lz1;-><init>(Lr5;Ls1;B)V

    .line 77
    .line 78
    .line 79
    goto :goto_1

    .line 80
    :cond_2
    move-object v5, p1

    .line 81
    :goto_1
    iget-object p1, p0, Ly3;->f:Ls1;

    .line 82
    .line 83
    if-eqz p1, :cond_3

    .line 84
    .line 85
    if-eq p2, p1, :cond_3

    .line 86
    .line 87
    new-instance v0, Lz1;

    .line 88
    .line 89
    invoke-direct {v0, p2, p1}, Lz1;-><init>(Lr5;Ls1;)V

    .line 90
    .line 91
    .line 92
    move-object v6, v0

    .line 93
    :goto_2
    move-object v7, p0

    .line 94
    goto :goto_3

    .line 95
    :cond_3
    move-object v6, p2

    .line 96
    goto :goto_2

    .line 97
    :goto_3
    invoke-direct/range {v2 .. v7}, La4;-><init>(ILm6;Ls1;Ls1;Ly3;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 98
    .line 99
    .line 100
    monitor-exit v1

    .line 101
    iget-boolean p0, v7, Ly3;->k:Z

    .line 102
    .line 103
    if-nez p0, :cond_5

    .line 104
    .line 105
    iget-boolean p0, v7, Ly3;->c:Z

    .line 106
    .line 107
    if-nez p0, :cond_5

    .line 108
    .line 109
    iget p0, v7, Ly3;->b:I

    .line 110
    .line 111
    monitor-enter v1

    .line 112
    :try_start_1
    sget p1, Lo6;->d:I

    .line 113
    .line 114
    add-int/lit8 p2, p1, 0x1

    .line 115
    .line 116
    sput p2, Lo6;->d:I

    .line 117
    .line 118
    iput p1, v7, Ly3;->b:I

    .line 119
    .line 120
    sget-object p2, Lo6;->c:Lm6;

    .line 121
    .line 122
    invoke-virtual {p2, p1}, Lm6;->e(I)Lm6;

    .line 123
    .line 124
    .line 125
    move-result-object p1

    .line 126
    sput-object p1, Lo6;->c:Lm6;
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 127
    .line 128
    monitor-exit v1

    .line 129
    iget-object p1, v7, Ly3;->a:Lm6;

    .line 130
    .line 131
    add-int/2addr p0, v8

    .line 132
    iget p2, v7, Ly3;->b:I

    .line 133
    .line 134
    :goto_4
    if-ge p0, p2, :cond_4

    .line 135
    .line 136
    invoke-virtual {p1, p0}, Lm6;->e(I)Lm6;

    .line 137
    .line 138
    .line 139
    move-result-object p1

    .line 140
    add-int/lit8 p0, p0, 0x1

    .line 141
    .line 142
    goto :goto_4

    .line 143
    :cond_4
    iput-object p1, v7, Ly3;->a:Lm6;

    .line 144
    .line 145
    return-object v2

    .line 146
    :catchall_0
    move-exception v0

    .line 147
    move-object p0, v0

    .line 148
    monitor-exit v1

    .line 149
    throw p0

    .line 150
    :cond_5
    return-object v2

    .line 151
    :catchall_1
    move-exception v0

    .line 152
    move-object p0, v0

    .line 153
    monitor-exit v1

    .line 154
    throw p0

    .line 155
    :cond_6
    const-string p0, "Cannot use a disposed snapshot"

    .line 156
    .line 157
    invoke-static {p0}, Lf;->o(Ljava/lang/String;)V

    .line 158
    .line 159
    .line 160
    throw v1
.end method
