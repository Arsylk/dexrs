.class public final Lb1;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# instance fields
.field public final a:Ls5;

.field public final b:Lb4;

.field public final c:Ljava/util/concurrent/atomic/AtomicReference;

.field public final d:Ljava/lang/Object;

.field public final e:Lw3;

.field public final f:Lf6;

.field public final g:Lp5;

.field public final h:Lx3;

.field public final i:Lx3;

.field public final j:Lp5;

.field public final k:Ln;

.field public final l:Ln;

.field public final m:Lp5;

.field public n:Lp5;

.field public o:Z

.field public final p:Ld1;

.field public final q:Lx0;

.field public r:Z


# direct methods
.method public constructor <init>(Ls5;Lb4;)V
    .registers 12

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lb1;->a:Ls5;

    .line 5
    .line 6
    iput-object p2, p0, Lb1;->b:Lb4;

    .line 7
    .line 8
    new-instance v0, Ljava/util/concurrent/atomic/AtomicReference;

    .line 9
    .line 10
    const/4 v1, 0x0

    .line 11
    invoke-direct {v0, v1}, Ljava/util/concurrent/atomic/AtomicReference;-><init>(Ljava/lang/Object;)V

    .line 12
    .line 13
    .line 14
    iput-object v0, p0, Lb1;->c:Ljava/util/concurrent/atomic/AtomicReference;

    .line 15
    .line 16
    new-instance v0, Ljava/lang/Object;

    .line 17
    .line 18
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    .line 19
    .line 20
    .line 21
    iput-object v0, p0, Lb1;->d:Ljava/lang/Object;

    .line 22
    .line 23
    new-instance v0, Lx3;

    .line 24
    .line 25
    invoke-direct {v0}, Lx3;-><init>()V

    .line 26
    .line 27
    .line 28
    new-instance v5, Lw3;

    .line 29
    .line 30
    invoke-direct {v5, v0}, Lw3;-><init>(Lx3;)V

    .line 31
    .line 32
    .line 33
    iput-object v5, p0, Lb1;->e:Lw3;

    .line 34
    .line 35
    new-instance v4, Lf6;

    .line 36
    .line 37
    invoke-direct {v4}, Lf6;-><init>()V

    .line 38
    .line 39
    .line 40
    sget-object v0, Ls5;->n:Ljava/util/concurrent/atomic/AtomicReference;

    .line 41
    .line 42
    invoke-virtual {v0}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    .line 43
    .line 44
    .line 45
    move-result-object v0

    .line 46
    check-cast v0, Ljava/lang/Boolean;

    .line 47
    .line 48
    invoke-virtual {v0}, Ljava/lang/Boolean;->booleanValue()Z

    .line 49
    .line 50
    .line 51
    move-result v0

    .line 52
    if-eqz v0, :cond_0

    .line 53
    .line 54
    new-instance v0, Lo3;

    .line 55
    .line 56
    invoke-direct {v0}, Lo3;-><init>()V

    .line 57
    .line 58
    .line 59
    iput-object v0, v4, Lf6;->j:Lo3;

    .line 60
    .line 61
    :cond_0
    iput-object v4, p0, Lb1;->f:Lf6;

    .line 62
    .line 63
    new-instance v0, Lp5;

    .line 64
    .line 65
    invoke-direct {v0}, Lp5;-><init>()V

    .line 66
    .line 67
    .line 68
    iput-object v0, p0, Lb1;->g:Lp5;

    .line 69
    .line 70
    new-instance v0, Lx3;

    .line 71
    .line 72
    invoke-direct {v0}, Lx3;-><init>()V

    .line 73
    .line 74
    .line 75
    iput-object v0, p0, Lb1;->h:Lx3;

    .line 76
    .line 77
    new-instance v0, Lx3;

    .line 78
    .line 79
    invoke-direct {v0}, Lx3;-><init>()V

    .line 80
    .line 81
    .line 82
    iput-object v0, p0, Lb1;->i:Lx3;

    .line 83
    .line 84
    new-instance v0, Lp5;

    .line 85
    .line 86
    invoke-direct {v0}, Lp5;-><init>()V

    .line 87
    .line 88
    .line 89
    iput-object v0, p0, Lb1;->j:Lp5;

    .line 90
    .line 91
    new-instance v6, Ln;

    .line 92
    .line 93
    invoke-direct {v6}, Ln;-><init>()V

    .line 94
    .line 95
    .line 96
    iput-object v6, p0, Lb1;->k:Ln;

    .line 97
    .line 98
    new-instance v7, Ln;

    .line 99
    .line 100
    invoke-direct {v7}, Ln;-><init>()V

    .line 101
    .line 102
    .line 103
    iput-object v7, p0, Lb1;->l:Ln;

    .line 104
    .line 105
    new-instance v0, Lp5;

    .line 106
    .line 107
    invoke-direct {v0}, Lp5;-><init>()V

    .line 108
    .line 109
    .line 110
    iput-object v0, p0, Lb1;->m:Lp5;

    .line 111
    .line 112
    new-instance v0, Lp5;

    .line 113
    .line 114
    invoke-direct {v0}, Lp5;-><init>()V

    .line 115
    .line 116
    .line 117
    iput-object v0, p0, Lb1;->n:Lp5;

    .line 118
    .line 119
    new-instance v0, Ld1;

    .line 120
    .line 121
    const/16 v1, 0xc

    .line 122
    .line 123
    invoke-direct {v0, v1}, Ld1;-><init>(B)V

    .line 124
    .line 125
    .line 126
    iput-object v0, p0, Lb1;->p:Ld1;

    .line 127
    .line 128
    new-instance v1, Lx0;

    .line 129
    .line 130
    move-object v8, p0

    .line 131
    move-object v3, p1

    .line 132
    move-object v2, p2

    .line 133
    invoke-direct/range {v1 .. v8}, Lx0;-><init>(Lb4;Ls5;Lf6;Lw3;Ln;Ln;Lb1;)V

    .line 134
    .line 135
    .line 136
    iput-object v1, v8, Lb1;->q:Lx0;

    .line 137
    .line 138
    sget-object p0, Lh0;->a:Le0;

    .line 139
    .line 140
    return-void
.end method


# virtual methods
.method public final a()V
    .registers 3

    .line 1
    iget-object v0, p0, Lb1;->c:Ljava/util/concurrent/atomic/AtomicReference;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    invoke-virtual {v0, v1}, Ljava/util/concurrent/atomic/AtomicReference;->set(Ljava/lang/Object;)V

    .line 5
    .line 6
    .line 7
    iget-object v0, p0, Lb1;->k:Ln;

    .line 8
    .line 9
    iget-object v0, v0, Ln;->c:Lz4;

    .line 10
    .line 11
    invoke-virtual {v0}, Lz4;->d()V

    .line 12
    .line 13
    .line 14
    iget-object v0, p0, Lb1;->l:Ln;

    .line 15
    .line 16
    iget-object v0, v0, Ln;->c:Lz4;

    .line 17
    .line 18
    invoke-virtual {v0}, Lz4;->d()V

    .line 19
    .line 20
    .line 21
    iget-object p0, p0, Lb1;->e:Lw3;

    .line 22
    .line 23
    iget-object v0, p0, Lw3;->a:Lx3;

    .line 24
    .line 25
    invoke-virtual {v0}, Lx3;->g()Z

    .line 26
    .line 27
    .line 28
    move-result v0

    .line 29
    if-nez v0, :cond_1

    .line 30
    .line 31
    new-instance v0, Ljava/util/ArrayList;

    .line 32
    .line 33
    new-instance v0, Ljava/util/ArrayList;

    .line 34
    .line 35
    new-instance v0, Ljava/util/ArrayList;

    .line 36
    .line 37
    new-instance v0, Ljava/util/ArrayList;

    .line 38
    .line 39
    iget-object v0, p0, Lw3;->a:Lx3;

    .line 40
    .line 41
    invoke-virtual {v0}, Lx3;->g()Z

    .line 42
    .line 43
    .line 44
    move-result v0

    .line 45
    if-nez v0, :cond_1

    .line 46
    .line 47
    const-string v0, "Compose:abandons"

    .line 48
    .line 49
    invoke-static {v0}, Landroid/os/Trace;->beginSection(Ljava/lang/String;)V

    .line 50
    .line 51
    .line 52
    :try_start_0
    invoke-virtual {p0}, Lw3;->iterator()Ljava/util/Iterator;

    .line 53
    .line 54
    .line 55
    move-result-object p0

    .line 56
    check-cast p0, Lv3;

    .line 57
    .line 58
    invoke-virtual {p0}, Lv3;->hasNext()Z

    .line 59
    .line 60
    .line 61
    move-result v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 62
    if-nez v0, :cond_0

    .line 63
    .line 64
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 65
    .line 66
    .line 67
    return-void

    .line 68
    :cond_0
    :try_start_1
    invoke-virtual {p0}, Lv3;->next()Ljava/lang/Object;

    .line 69
    .line 70
    .line 71
    move-result-object v0

    .line 72
    invoke-static {v0}, Lw0;->a(Ljava/lang/Object;)V

    .line 73
    .line 74
    .line 75
    invoke-virtual {p0}, Lv3;->remove()V

    .line 76
    .line 77
    .line 78
    throw v1
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 79
    :catchall_0
    move-exception p0

    .line 80
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 81
    .line 82
    .line 83
    throw p0

    .line 84
    :cond_1
    return-void
.end method

.method public final b(Ljava/lang/Object;Z)V
    .registers 22

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    iget-object v2, v0, Lb1;->g:Lp5;

    .line 6
    .line 7
    iget-object v2, v2, Lp5;->a:Ljava/lang/Object;

    .line 8
    .line 9
    check-cast v2, Ls3;

    .line 10
    .line 11
    invoke-virtual {v2, v1}, Ls3;->d(Ljava/lang/Object;)Ljava/lang/Object;

    .line 12
    .line 13
    .line 14
    move-result-object v2

    .line 15
    if-eqz v2, :cond_6

    .line 16
    .line 17
    instance-of v3, v2, Lx3;

    .line 18
    .line 19
    const/4 v4, 0x1

    .line 20
    iget-object v5, v0, Lb1;->h:Lx3;

    .line 21
    .line 22
    iget-object v6, v0, Lb1;->i:Lx3;

    .line 23
    .line 24
    iget-object v0, v0, Lb1;->m:Lp5;

    .line 25
    .line 26
    if-eqz v3, :cond_4

    .line 27
    .line 28
    check-cast v2, Lx3;

    .line 29
    .line 30
    iget-object v3, v2, Lx3;->b:[Ljava/lang/Object;

    .line 31
    .line 32
    iget-object v2, v2, Lx3;->a:[J

    .line 33
    .line 34
    array-length v7, v2

    .line 35
    add-int/lit8 v7, v7, -0x2

    .line 36
    .line 37
    if-ltz v7, :cond_6

    .line 38
    .line 39
    const/4 v9, 0x0

    .line 40
    :goto_0
    aget-wide v10, v2, v9

    .line 41
    .line 42
    not-long v12, v10

    .line 43
    const/4 v14, 0x7

    .line 44
    shl-long/2addr v12, v14

    .line 45
    and-long/2addr v12, v10

    .line 46
    const-wide v14, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 47
    .line 48
    .line 49
    .line 50
    .line 51
    and-long/2addr v12, v14

    .line 52
    cmp-long v12, v12, v14

    .line 53
    .line 54
    if-eqz v12, :cond_3

    .line 55
    .line 56
    sub-int v12, v9, v7

    .line 57
    .line 58
    not-int v12, v12

    .line 59
    ushr-int/lit8 v12, v12, 0x1f

    .line 60
    .line 61
    const/16 v13, 0x8

    .line 62
    .line 63
    rsub-int/lit8 v12, v12, 0x8

    .line 64
    .line 65
    const/4 v14, 0x0

    .line 66
    :goto_1
    if-ge v14, v12, :cond_2

    .line 67
    .line 68
    const-wide/16 v15, 0xff

    .line 69
    .line 70
    and-long/2addr v15, v10

    .line 71
    const-wide/16 v17, 0x80

    .line 72
    .line 73
    cmp-long v15, v15, v17

    .line 74
    .line 75
    if-gez v15, :cond_1

    .line 76
    .line 77
    shl-int/lit8 v15, v9, 0x3

    .line 78
    .line 79
    add-int/2addr v15, v14

    .line 80
    aget-object v15, v3, v15

    .line 81
    .line 82
    check-cast v15, Lo5;

    .line 83
    .line 84
    invoke-virtual {v0, v1, v15}, Lp5;->b(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 85
    .line 86
    .line 87
    move-result v16

    .line 88
    if-nez v16, :cond_1

    .line 89
    .line 90
    invoke-virtual {v15, v1}, Lo5;->b(Ljava/lang/Object;)I

    .line 91
    .line 92
    .line 93
    move-result v8

    .line 94
    if-eq v8, v4, :cond_1

    .line 95
    .line 96
    iget-object v8, v15, Lo5;->g:Ls3;

    .line 97
    .line 98
    if-eqz v8, :cond_0

    .line 99
    .line 100
    if-nez p2, :cond_0

    .line 101
    .line 102
    invoke-virtual {v6, v15}, Lx3;->a(Ljava/lang/Object;)Z

    .line 103
    .line 104
    .line 105
    goto :goto_2

    .line 106
    :cond_0
    invoke-virtual {v5, v15}, Lx3;->a(Ljava/lang/Object;)Z

    .line 107
    .line 108
    .line 109
    :cond_1
    :goto_2
    shr-long/2addr v10, v13

    .line 110
    add-int/lit8 v14, v14, 0x1

    .line 111
    .line 112
    goto :goto_1

    .line 113
    :cond_2
    if-ne v12, v13, :cond_6

    .line 114
    .line 115
    :cond_3
    if-eq v9, v7, :cond_6

    .line 116
    .line 117
    add-int/lit8 v9, v9, 0x1

    .line 118
    .line 119
    goto :goto_0

    .line 120
    :cond_4
    check-cast v2, Lo5;

    .line 121
    .line 122
    invoke-virtual {v0, v1, v2}, Lp5;->b(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 123
    .line 124
    .line 125
    move-result v0

    .line 126
    if-nez v0, :cond_6

    .line 127
    .line 128
    invoke-virtual {v2, v1}, Lo5;->b(Ljava/lang/Object;)I

    .line 129
    .line 130
    .line 131
    move-result v0

    .line 132
    if-eq v0, v4, :cond_6

    .line 133
    .line 134
    iget-object v0, v2, Lo5;->g:Ls3;

    .line 135
    .line 136
    if-eqz v0, :cond_5

    .line 137
    .line 138
    if-nez p2, :cond_5

    .line 139
    .line 140
    invoke-virtual {v6, v2}, Lx3;->a(Ljava/lang/Object;)Z

    .line 141
    .line 142
    .line 143
    return-void

    .line 144
    :cond_5
    invoke-virtual {v5, v2}, Lx3;->a(Ljava/lang/Object;)Z

    .line 145
    .line 146
    .line 147
    :cond_6
    return-void
.end method

.method public final c(Ljava/util/Set;Z)V
    .registers 33

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    move/from16 v2, p2

    .line 6
    .line 7
    instance-of v3, v1, Lz5;

    .line 8
    .line 9
    const/4 v4, 0x0

    .line 10
    if-nez v3, :cond_24

    .line 11
    .line 12
    invoke-interface {v1}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    .line 13
    .line 14
    .line 15
    move-result-object v1

    .line 16
    :cond_0
    :goto_0
    invoke-interface {v1}, Ljava/util/Iterator;->hasNext()Z

    .line 17
    .line 18
    .line 19
    move-result v3

    .line 20
    const/16 v13, 0x8

    .line 21
    .line 22
    if-eqz v3, :cond_7

    .line 23
    .line 24
    invoke-interface {v1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 25
    .line 26
    .line 27
    move-result-object v3

    .line 28
    instance-of v14, v3, Lo5;

    .line 29
    .line 30
    if-eqz v14, :cond_1

    .line 31
    .line 32
    check-cast v3, Lo5;

    .line 33
    .line 34
    invoke-virtual {v3, v4}, Lo5;->b(Ljava/lang/Object;)I

    .line 35
    .line 36
    .line 37
    goto :goto_0

    .line 38
    :cond_1
    invoke-virtual {v0, v3, v2}, Lb1;->b(Ljava/lang/Object;Z)V

    .line 39
    .line 40
    .line 41
    iget-object v14, v0, Lb1;->j:Lp5;

    .line 42
    .line 43
    iget-object v14, v14, Lp5;->a:Ljava/lang/Object;

    .line 44
    .line 45
    check-cast v14, Ls3;

    .line 46
    .line 47
    invoke-virtual {v14, v3}, Ls3;->d(Ljava/lang/Object;)Ljava/lang/Object;

    .line 48
    .line 49
    .line 50
    move-result-object v3

    .line 51
    if-eqz v3, :cond_0

    .line 52
    .line 53
    instance-of v14, v3, Lx3;

    .line 54
    .line 55
    if-eqz v14, :cond_6

    .line 56
    .line 57
    check-cast v3, Lx3;

    .line 58
    .line 59
    iget-object v14, v3, Lx3;->b:[Ljava/lang/Object;

    .line 60
    .line 61
    iget-object v3, v3, Lx3;->a:[J

    .line 62
    .line 63
    array-length v15, v3

    .line 64
    add-int/lit8 v15, v15, -0x2

    .line 65
    .line 66
    if-ltz v15, :cond_0

    .line 67
    .line 68
    const/4 v5, 0x0

    .line 69
    const-wide/16 v16, 0x80

    .line 70
    .line 71
    const-wide/16 v18, 0xff

    .line 72
    .line 73
    :goto_1
    aget-wide v7, v3, v5

    .line 74
    .line 75
    const/16 p1, 0x7

    .line 76
    .line 77
    const-wide v20, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 78
    .line 79
    .line 80
    .line 81
    .line 82
    not-long v9, v7

    .line 83
    shl-long v9, v9, p1

    .line 84
    .line 85
    and-long/2addr v9, v7

    .line 86
    and-long v9, v9, v20

    .line 87
    .line 88
    cmp-long v6, v9, v20

    .line 89
    .line 90
    if-eqz v6, :cond_5

    .line 91
    .line 92
    sub-int v6, v5, v15

    .line 93
    .line 94
    not-int v6, v6

    .line 95
    ushr-int/lit8 v6, v6, 0x1f

    .line 96
    .line 97
    rsub-int/lit8 v6, v6, 0x8

    .line 98
    .line 99
    const/4 v9, 0x0

    .line 100
    :goto_2
    if-ge v9, v6, :cond_4

    .line 101
    .line 102
    and-long v10, v7, v18

    .line 103
    .line 104
    cmp-long v10, v10, v16

    .line 105
    .line 106
    if-gez v10, :cond_3

    .line 107
    .line 108
    shl-int/lit8 v10, v5, 0x3

    .line 109
    .line 110
    add-int/2addr v10, v9

    .line 111
    aget-object v10, v14, v10

    .line 112
    .line 113
    if-nez v10, :cond_2

    .line 114
    .line 115
    invoke-virtual {v0, v4, v2}, Lb1;->b(Ljava/lang/Object;Z)V

    .line 116
    .line 117
    .line 118
    goto :goto_3

    .line 119
    :cond_2
    new-instance v0, Ljava/lang/ClassCastException;

    .line 120
    .line 121
    invoke-direct {v0}, Ljava/lang/ClassCastException;-><init>()V

    .line 122
    .line 123
    .line 124
    throw v0

    .line 125
    :cond_3
    :goto_3
    shr-long/2addr v7, v13

    .line 126
    add-int/lit8 v9, v9, 0x1

    .line 127
    .line 128
    goto :goto_2

    .line 129
    :cond_4
    if-ne v6, v13, :cond_0

    .line 130
    .line 131
    :cond_5
    if-eq v5, v15, :cond_0

    .line 132
    .line 133
    add-int/lit8 v5, v5, 0x1

    .line 134
    .line 135
    goto :goto_1

    .line 136
    :cond_6
    new-instance v0, Ljava/lang/ClassCastException;

    .line 137
    .line 138
    invoke-direct {v0}, Ljava/lang/ClassCastException;-><init>()V

    .line 139
    .line 140
    .line 141
    throw v0

    .line 142
    :cond_7
    const/16 p1, 0x7

    .line 143
    .line 144
    const-wide/16 v16, 0x80

    .line 145
    .line 146
    const-wide/16 v18, 0xff

    .line 147
    .line 148
    const-wide v20, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 149
    .line 150
    .line 151
    .line 152
    .line 153
    iget-object v1, v0, Lb1;->g:Lp5;

    .line 154
    .line 155
    iget-object v3, v0, Lb1;->h:Lx3;

    .line 156
    .line 157
    if-eqz v2, :cond_16

    .line 158
    .line 159
    iget-object v2, v0, Lb1;->i:Lx3;

    .line 160
    .line 161
    invoke-virtual {v2}, Lx3;->h()Z

    .line 162
    .line 163
    .line 164
    move-result v4

    .line 165
    if-eqz v4, :cond_16

    .line 166
    .line 167
    iget-object v1, v1, Lp5;->a:Ljava/lang/Object;

    .line 168
    .line 169
    check-cast v1, Ls3;

    .line 170
    .line 171
    iget-object v4, v1, Ls3;->a:[J

    .line 172
    .line 173
    array-length v5, v4

    .line 174
    add-int/lit8 v5, v5, -0x2

    .line 175
    .line 176
    if-ltz v5, :cond_15

    .line 177
    .line 178
    const/4 v6, 0x0

    .line 179
    :goto_4
    aget-wide v7, v4, v6

    .line 180
    .line 181
    not-long v9, v7

    .line 182
    shl-long v9, v9, p1

    .line 183
    .line 184
    and-long/2addr v9, v7

    .line 185
    and-long v9, v9, v20

    .line 186
    .line 187
    cmp-long v9, v9, v20

    .line 188
    .line 189
    if-eqz v9, :cond_14

    .line 190
    .line 191
    sub-int v9, v6, v5

    .line 192
    .line 193
    not-int v9, v9

    .line 194
    ushr-int/lit8 v9, v9, 0x1f

    .line 195
    .line 196
    rsub-int/lit8 v9, v9, 0x8

    .line 197
    .line 198
    const/4 v10, 0x0

    .line 199
    :goto_5
    if-ge v10, v9, :cond_13

    .line 200
    .line 201
    and-long v14, v7, v18

    .line 202
    .line 203
    cmp-long v11, v14, v16

    .line 204
    .line 205
    if-gez v11, :cond_12

    .line 206
    .line 207
    shl-int/lit8 v11, v6, 0x3

    .line 208
    .line 209
    add-int/2addr v11, v10

    .line 210
    iget-object v14, v1, Ls3;->b:[Ljava/lang/Object;

    .line 211
    .line 212
    aget-object v14, v14, v11

    .line 213
    .line 214
    iget-object v14, v1, Ls3;->c:[Ljava/lang/Object;

    .line 215
    .line 216
    aget-object v14, v14, v11

    .line 217
    .line 218
    instance-of v15, v14, Lx3;

    .line 219
    .line 220
    if-eqz v15, :cond_f

    .line 221
    .line 222
    check-cast v14, Lx3;

    .line 223
    .line 224
    iget-object v15, v14, Lx3;->b:[Ljava/lang/Object;

    .line 225
    .line 226
    iget-object v12, v14, Lx3;->a:[J

    .line 227
    .line 228
    move/from16 v22, v13

    .line 229
    .line 230
    array-length v13, v12

    .line 231
    add-int/lit8 v13, v13, -0x2

    .line 232
    .line 233
    if-ltz v13, :cond_d

    .line 234
    .line 235
    move-wide/from16 v23, v7

    .line 236
    .line 237
    const/4 v0, 0x0

    .line 238
    :goto_6
    aget-wide v7, v12, v0

    .line 239
    .line 240
    move-object/from16 p2, v4

    .line 241
    .line 242
    move/from16 v25, v5

    .line 243
    .line 244
    not-long v4, v7

    .line 245
    shl-long v4, v4, p1

    .line 246
    .line 247
    and-long/2addr v4, v7

    .line 248
    and-long v4, v4, v20

    .line 249
    .line 250
    cmp-long v4, v4, v20

    .line 251
    .line 252
    if-eqz v4, :cond_c

    .line 253
    .line 254
    sub-int v4, v0, v13

    .line 255
    .line 256
    not-int v4, v4

    .line 257
    ushr-int/lit8 v4, v4, 0x1f

    .line 258
    .line 259
    rsub-int/lit8 v4, v4, 0x8

    .line 260
    .line 261
    const/4 v5, 0x0

    .line 262
    :goto_7
    if-ge v5, v4, :cond_b

    .line 263
    .line 264
    and-long v26, v7, v18

    .line 265
    .line 266
    cmp-long v26, v26, v16

    .line 267
    .line 268
    if-gez v26, :cond_9

    .line 269
    .line 270
    shl-int/lit8 v26, v0, 0x3

    .line 271
    .line 272
    move/from16 v27, v5

    .line 273
    .line 274
    add-int v5, v26, v27

    .line 275
    .line 276
    aget-object v26, v15, v5

    .line 277
    .line 278
    move-wide/from16 v28, v7

    .line 279
    .line 280
    move-object/from16 v7, v26

    .line 281
    .line 282
    check-cast v7, Lo5;

    .line 283
    .line 284
    invoke-virtual {v2, v7}, Lx3;->c(Ljava/lang/Object;)Z

    .line 285
    .line 286
    .line 287
    move-result v8

    .line 288
    if-nez v8, :cond_8

    .line 289
    .line 290
    invoke-virtual {v3, v7}, Lx3;->c(Ljava/lang/Object;)Z

    .line 291
    .line 292
    .line 293
    move-result v7

    .line 294
    if-eqz v7, :cond_a

    .line 295
    .line 296
    :cond_8
    invoke-virtual {v14, v5}, Lx3;->j(I)V

    .line 297
    .line 298
    .line 299
    goto :goto_8

    .line 300
    :cond_9
    move/from16 v27, v5

    .line 301
    .line 302
    move-wide/from16 v28, v7

    .line 303
    .line 304
    :cond_a
    :goto_8
    shr-long v7, v28, v22

    .line 305
    .line 306
    add-int/lit8 v5, v27, 0x1

    .line 307
    .line 308
    goto :goto_7

    .line 309
    :cond_b
    move/from16 v5, v22

    .line 310
    .line 311
    if-ne v4, v5, :cond_e

    .line 312
    .line 313
    :cond_c
    if-eq v0, v13, :cond_e

    .line 314
    .line 315
    add-int/lit8 v0, v0, 0x1

    .line 316
    .line 317
    move-object/from16 v4, p2

    .line 318
    .line 319
    move/from16 v5, v25

    .line 320
    .line 321
    const/16 v22, 0x8

    .line 322
    .line 323
    goto :goto_6

    .line 324
    :cond_d
    move-object/from16 p2, v4

    .line 325
    .line 326
    move/from16 v25, v5

    .line 327
    .line 328
    move-wide/from16 v23, v7

    .line 329
    .line 330
    :cond_e
    invoke-virtual {v14}, Lx3;->g()Z

    .line 331
    .line 332
    .line 333
    move-result v0

    .line 334
    goto :goto_9

    .line 335
    :cond_f
    move-object/from16 p2, v4

    .line 336
    .line 337
    move/from16 v25, v5

    .line 338
    .line 339
    move-wide/from16 v23, v7

    .line 340
    .line 341
    invoke-virtual {v14}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 342
    .line 343
    .line 344
    check-cast v14, Lo5;

    .line 345
    .line 346
    invoke-virtual {v2, v14}, Lx3;->c(Ljava/lang/Object;)Z

    .line 347
    .line 348
    .line 349
    move-result v0

    .line 350
    if-nez v0, :cond_10

    .line 351
    .line 352
    invoke-virtual {v3, v14}, Lx3;->c(Ljava/lang/Object;)Z

    .line 353
    .line 354
    .line 355
    move-result v0

    .line 356
    if-nez v0, :cond_10

    .line 357
    .line 358
    const/4 v0, 0x0

    .line 359
    goto :goto_9

    .line 360
    :cond_10
    const/4 v0, 0x1

    .line 361
    :goto_9
    if-eqz v0, :cond_11

    .line 362
    .line 363
    invoke-virtual {v1, v11}, Ls3;->g(I)Ljava/lang/Object;

    .line 364
    .line 365
    .line 366
    :cond_11
    const/16 v5, 0x8

    .line 367
    .line 368
    goto :goto_a

    .line 369
    :cond_12
    move-object/from16 p2, v4

    .line 370
    .line 371
    move/from16 v25, v5

    .line 372
    .line 373
    move-wide/from16 v23, v7

    .line 374
    .line 375
    move v5, v13

    .line 376
    :goto_a
    shr-long v7, v23, v5

    .line 377
    .line 378
    add-int/lit8 v10, v10, 0x1

    .line 379
    .line 380
    move-object/from16 v4, p2

    .line 381
    .line 382
    move v13, v5

    .line 383
    move/from16 v5, v25

    .line 384
    .line 385
    goto/16 :goto_5

    .line 386
    .line 387
    :cond_13
    move-object/from16 p2, v4

    .line 388
    .line 389
    move/from16 v25, v5

    .line 390
    .line 391
    move v5, v13

    .line 392
    if-ne v9, v5, :cond_15

    .line 393
    .line 394
    move/from16 v5, v25

    .line 395
    .line 396
    goto :goto_b

    .line 397
    :cond_14
    move-object/from16 p2, v4

    .line 398
    .line 399
    :goto_b
    if-eq v6, v5, :cond_15

    .line 400
    .line 401
    add-int/lit8 v6, v6, 0x1

    .line 402
    .line 403
    const/16 v13, 0x8

    .line 404
    .line 405
    move-object/from16 v4, p2

    .line 406
    .line 407
    goto/16 :goto_4

    .line 408
    .line 409
    :cond_15
    invoke-virtual {v2}, Lx3;->b()V

    .line 410
    .line 411
    .line 412
    invoke-virtual/range {p0 .. p0}, Lb1;->g()V

    .line 413
    .line 414
    .line 415
    return-void

    .line 416
    :cond_16
    invoke-virtual {v3}, Lx3;->h()Z

    .line 417
    .line 418
    .line 419
    move-result v0

    .line 420
    if-eqz v0, :cond_23

    .line 421
    .line 422
    iget-object v0, v1, Lp5;->a:Ljava/lang/Object;

    .line 423
    .line 424
    check-cast v0, Ls3;

    .line 425
    .line 426
    iget-object v1, v0, Ls3;->a:[J

    .line 427
    .line 428
    array-length v2, v1

    .line 429
    add-int/lit8 v2, v2, -0x2

    .line 430
    .line 431
    if-ltz v2, :cond_22

    .line 432
    .line 433
    const/4 v4, 0x0

    .line 434
    :goto_c
    aget-wide v5, v1, v4

    .line 435
    .line 436
    not-long v7, v5

    .line 437
    shl-long v7, v7, p1

    .line 438
    .line 439
    and-long/2addr v7, v5

    .line 440
    and-long v7, v7, v20

    .line 441
    .line 442
    cmp-long v7, v7, v20

    .line 443
    .line 444
    if-eqz v7, :cond_21

    .line 445
    .line 446
    sub-int v7, v4, v2

    .line 447
    .line 448
    not-int v7, v7

    .line 449
    ushr-int/lit8 v7, v7, 0x1f

    .line 450
    .line 451
    const/16 v22, 0x8

    .line 452
    .line 453
    rsub-int/lit8 v13, v7, 0x8

    .line 454
    .line 455
    const/4 v7, 0x0

    .line 456
    :goto_d
    if-ge v7, v13, :cond_20

    .line 457
    .line 458
    and-long v8, v5, v18

    .line 459
    .line 460
    cmp-long v8, v8, v16

    .line 461
    .line 462
    if-gez v8, :cond_1f

    .line 463
    .line 464
    shl-int/lit8 v8, v4, 0x3

    .line 465
    .line 466
    add-int/2addr v8, v7

    .line 467
    iget-object v9, v0, Ls3;->b:[Ljava/lang/Object;

    .line 468
    .line 469
    aget-object v9, v9, v8

    .line 470
    .line 471
    iget-object v9, v0, Ls3;->c:[Ljava/lang/Object;

    .line 472
    .line 473
    aget-object v9, v9, v8

    .line 474
    .line 475
    instance-of v10, v9, Lx3;

    .line 476
    .line 477
    if-eqz v10, :cond_1d

    .line 478
    .line 479
    check-cast v9, Lx3;

    .line 480
    .line 481
    iget-object v10, v9, Lx3;->b:[Ljava/lang/Object;

    .line 482
    .line 483
    iget-object v11, v9, Lx3;->a:[J

    .line 484
    .line 485
    array-length v12, v11

    .line 486
    add-int/lit8 v12, v12, -0x2

    .line 487
    .line 488
    if-ltz v12, :cond_1b

    .line 489
    .line 490
    move-wide/from16 v23, v5

    .line 491
    .line 492
    const/4 v14, 0x0

    .line 493
    :goto_e
    aget-wide v5, v11, v14

    .line 494
    .line 495
    move-object v15, v10

    .line 496
    move-object/from16 v25, v11

    .line 497
    .line 498
    not-long v10, v5

    .line 499
    shl-long v10, v10, p1

    .line 500
    .line 501
    and-long/2addr v10, v5

    .line 502
    and-long v10, v10, v20

    .line 503
    .line 504
    cmp-long v10, v10, v20

    .line 505
    .line 506
    if-eqz v10, :cond_1a

    .line 507
    .line 508
    sub-int v10, v14, v12

    .line 509
    .line 510
    not-int v10, v10

    .line 511
    ushr-int/lit8 v10, v10, 0x1f

    .line 512
    .line 513
    const/16 v22, 0x8

    .line 514
    .line 515
    rsub-int/lit8 v10, v10, 0x8

    .line 516
    .line 517
    const/4 v11, 0x0

    .line 518
    :goto_f
    if-ge v11, v10, :cond_19

    .line 519
    .line 520
    and-long v26, v5, v18

    .line 521
    .line 522
    cmp-long v26, v26, v16

    .line 523
    .line 524
    if-gez v26, :cond_18

    .line 525
    .line 526
    shl-int/lit8 v26, v14, 0x3

    .line 527
    .line 528
    move-object/from16 v27, v1

    .line 529
    .line 530
    add-int v1, v26, v11

    .line 531
    .line 532
    aget-object v26, v15, v1

    .line 533
    .line 534
    move-wide/from16 v28, v5

    .line 535
    .line 536
    move-object/from16 v5, v26

    .line 537
    .line 538
    check-cast v5, Lo5;

    .line 539
    .line 540
    invoke-virtual {v3, v5}, Lx3;->c(Ljava/lang/Object;)Z

    .line 541
    .line 542
    .line 543
    move-result v5

    .line 544
    if-eqz v5, :cond_17

    .line 545
    .line 546
    invoke-virtual {v9, v1}, Lx3;->j(I)V

    .line 547
    .line 548
    .line 549
    :cond_17
    :goto_10
    const/16 v5, 0x8

    .line 550
    .line 551
    goto :goto_11

    .line 552
    :cond_18
    move-object/from16 v27, v1

    .line 553
    .line 554
    move-wide/from16 v28, v5

    .line 555
    .line 556
    goto :goto_10

    .line 557
    :goto_11
    shr-long v28, v28, v5

    .line 558
    .line 559
    add-int/lit8 v11, v11, 0x1

    .line 560
    .line 561
    move-object/from16 v1, v27

    .line 562
    .line 563
    move-wide/from16 v5, v28

    .line 564
    .line 565
    goto :goto_f

    .line 566
    :cond_19
    move-object/from16 v27, v1

    .line 567
    .line 568
    const/16 v5, 0x8

    .line 569
    .line 570
    if-ne v10, v5, :cond_1c

    .line 571
    .line 572
    goto :goto_12

    .line 573
    :cond_1a
    move-object/from16 v27, v1

    .line 574
    .line 575
    :goto_12
    if-eq v14, v12, :cond_1c

    .line 576
    .line 577
    add-int/lit8 v14, v14, 0x1

    .line 578
    .line 579
    move-object v10, v15

    .line 580
    move-object/from16 v11, v25

    .line 581
    .line 582
    move-object/from16 v1, v27

    .line 583
    .line 584
    goto :goto_e

    .line 585
    :cond_1b
    move-object/from16 v27, v1

    .line 586
    .line 587
    move-wide/from16 v23, v5

    .line 588
    .line 589
    :cond_1c
    invoke-virtual {v9}, Lx3;->g()Z

    .line 590
    .line 591
    .line 592
    move-result v1

    .line 593
    goto :goto_13

    .line 594
    :cond_1d
    move-object/from16 v27, v1

    .line 595
    .line 596
    move-wide/from16 v23, v5

    .line 597
    .line 598
    invoke-virtual {v9}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 599
    .line 600
    .line 601
    check-cast v9, Lo5;

    .line 602
    .line 603
    invoke-virtual {v3, v9}, Lx3;->c(Ljava/lang/Object;)Z

    .line 604
    .line 605
    .line 606
    move-result v1

    .line 607
    :goto_13
    if-eqz v1, :cond_1e

    .line 608
    .line 609
    invoke-virtual {v0, v8}, Ls3;->g(I)Ljava/lang/Object;

    .line 610
    .line 611
    .line 612
    :cond_1e
    :goto_14
    const/16 v5, 0x8

    .line 613
    .line 614
    goto :goto_15

    .line 615
    :cond_1f
    move-object/from16 v27, v1

    .line 616
    .line 617
    move-wide/from16 v23, v5

    .line 618
    .line 619
    goto :goto_14

    .line 620
    :goto_15
    shr-long v8, v23, v5

    .line 621
    .line 622
    add-int/lit8 v7, v7, 0x1

    .line 623
    .line 624
    move-wide v5, v8

    .line 625
    move-object/from16 v1, v27

    .line 626
    .line 627
    goto/16 :goto_d

    .line 628
    .line 629
    :cond_20
    move-object/from16 v27, v1

    .line 630
    .line 631
    const/16 v5, 0x8

    .line 632
    .line 633
    if-ne v13, v5, :cond_22

    .line 634
    .line 635
    goto :goto_16

    .line 636
    :cond_21
    move-object/from16 v27, v1

    .line 637
    .line 638
    :goto_16
    if-eq v4, v2, :cond_22

    .line 639
    .line 640
    add-int/lit8 v4, v4, 0x1

    .line 641
    .line 642
    move-object/from16 v1, v27

    .line 643
    .line 644
    goto/16 :goto_c

    .line 645
    .line 646
    :cond_22
    invoke-virtual/range {p0 .. p0}, Lb1;->g()V

    .line 647
    .line 648
    .line 649
    invoke-virtual {v3}, Lx3;->b()V

    .line 650
    .line 651
    .line 652
    :cond_23
    return-void

    .line 653
    :cond_24
    throw v4
.end method

.method public final d()V
    .registers 5

    .line 1
    iget-object v0, p0, Lb1;->d:Ljava/lang/Object;

    .line 2
    .line 3
    monitor-enter v0

    .line 4
    :try_start_0
    iget-object v1, p0, Lb1;->k:Ln;

    .line 5
    .line 6
    invoke-virtual {p0, v1}, Lb1;->e(Ln;)V

    .line 7
    .line 8
    .line 9
    invoke-virtual {p0}, Lb1;->j()V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 10
    .line 11
    .line 12
    monitor-exit v0

    .line 13
    return-void

    .line 14
    :catchall_0
    move-exception v1

    .line 15
    :try_start_1
    iget-object v2, p0, Lb1;->e:Lw3;

    .line 16
    .line 17
    iget-object v2, v2, Lw3;->a:Lx3;

    .line 18
    .line 19
    invoke-virtual {v2}, Lx3;->g()Z

    .line 20
    .line 21
    .line 22
    move-result v2

    .line 23
    if-nez v2, :cond_1

    .line 24
    .line 25
    iget-object v2, p0, Lb1;->e:Lw3;

    .line 26
    .line 27
    new-instance v3, Ljava/util/ArrayList;

    .line 28
    .line 29
    new-instance v3, Ljava/util/ArrayList;

    .line 30
    .line 31
    new-instance v3, Ljava/util/ArrayList;

    .line 32
    .line 33
    new-instance v3, Ljava/util/ArrayList;

    .line 34
    .line 35
    iget-object v3, v2, Lw3;->a:Lx3;

    .line 36
    .line 37
    invoke-virtual {v3}, Lx3;->g()Z

    .line 38
    .line 39
    .line 40
    move-result v3

    .line 41
    if-nez v3, :cond_1

    .line 42
    .line 43
    const-string v3, "Compose:abandons"

    .line 44
    .line 45
    invoke-static {v3}, Landroid/os/Trace;->beginSection(Ljava/lang/String;)V
    :try_end_1
    .catch Ljava/lang/Exception; {:try_start_1 .. :try_end_1} :catch_0
    .catchall {:try_start_1 .. :try_end_1} :catchall_2

    .line 46
    .line 47
    .line 48
    :try_start_2
    invoke-virtual {v2}, Lw3;->iterator()Ljava/util/Iterator;

    .line 49
    .line 50
    .line 51
    move-result-object v2

    .line 52
    check-cast v2, Lv3;

    .line 53
    .line 54
    invoke-virtual {v2}, Lv3;->hasNext()Z

    .line 55
    .line 56
    .line 57
    move-result v3
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    .line 58
    if-nez v3, :cond_0

    .line 59
    .line 60
    :try_start_3
    invoke-static {}, Landroid/os/Trace;->endSection()V
    :try_end_3
    .catch Ljava/lang/Exception; {:try_start_3 .. :try_end_3} :catch_0
    .catchall {:try_start_3 .. :try_end_3} :catchall_2

    .line 61
    .line 62
    .line 63
    goto :goto_0

    .line 64
    :cond_0
    :try_start_4
    invoke-virtual {v2}, Lv3;->next()Ljava/lang/Object;

    .line 65
    .line 66
    .line 67
    move-result-object v1

    .line 68
    invoke-static {v1}, Lw0;->a(Ljava/lang/Object;)V

    .line 69
    .line 70
    .line 71
    invoke-virtual {v2}, Lv3;->remove()V

    .line 72
    .line 73
    .line 74
    const/4 v1, 0x0

    .line 75
    throw v1
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_1

    .line 76
    :catchall_1
    move-exception v1

    .line 77
    :try_start_5
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 78
    .line 79
    .line 80
    throw v1

    .line 81
    :cond_1
    :goto_0
    throw v1
    :try_end_5
    .catch Ljava/lang/Exception; {:try_start_5 .. :try_end_5} :catch_0
    .catchall {:try_start_5 .. :try_end_5} :catchall_2

    .line 82
    :catch_0
    move-exception v1

    .line 83
    :try_start_6
    invoke-virtual {p0}, Lb1;->a()V

    .line 84
    .line 85
    .line 86
    throw v1
    :try_end_6
    .catchall {:try_start_6 .. :try_end_6} :catchall_2

    .line 87
    :catchall_2
    move-exception p0

    .line 88
    monitor-exit v0

    .line 89
    throw p0
.end method

.method public final e(Ln;)V
    .registers 33

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    iget-object v2, v0, Lb1;->b:Lb4;

    .line 6
    .line 7
    iget-object v3, v0, Lb1;->l:Ln;

    .line 8
    .line 9
    new-instance v4, La1;

    .line 10
    .line 11
    iget-object v5, v0, Lb1;->e:Lw3;

    .line 12
    .line 13
    invoke-direct {v4, v5}, La1;-><init>(Lw3;)V

    .line 14
    .line 15
    .line 16
    :try_start_0
    iget-object v5, v1, Ln;->c:Lz4;

    .line 17
    .line 18
    invoke-virtual {v5}, Lz4;->g()Z

    .line 19
    .line 20
    .line 21
    move-result v5
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_7

    .line 22
    if-eqz v5, :cond_0

    .line 23
    .line 24
    iget-object v0, v3, Ln;->c:Lz4;

    .line 25
    .line 26
    invoke-virtual {v0}, Lz4;->g()Z

    .line 27
    .line 28
    .line 29
    move-result v0

    .line 30
    if-eqz v0, :cond_12

    .line 31
    .line 32
    invoke-virtual {v4}, La1;->a()V

    .line 33
    .line 34
    .line 35
    return-void

    .line 36
    :cond_0
    :try_start_1
    const-string v5, "Compose:applyChanges"

    .line 37
    .line 38
    invoke-static {v5}, Landroid/os/Trace;->beginSection(Ljava/lang/String;)V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_7

    .line 39
    .line 40
    .line 41
    :try_start_2
    iget-object v5, v0, Lb1;->f:Lf6;

    .line 42
    .line 43
    invoke-virtual {v5}, Lf6;->c()Lh6;

    .line 44
    .line 45
    .line 46
    move-result-object v5
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_5

    .line 47
    const/4 v6, 0x0

    .line 48
    :try_start_3
    iget-object v1, v1, Ln;->c:Lz4;

    .line 49
    .line 50
    invoke-virtual {v1, v2, v5, v4}, Lz4;->f(Lb4;Lh6;La1;)V
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_3

    .line 51
    .line 52
    .line 53
    const/4 v1, 0x1

    .line 54
    :try_start_4
    invoke-virtual {v5, v1}, Lh6;->e(Z)V
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_5

    .line 55
    .line 56
    .line 57
    :try_start_5
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 58
    .line 59
    .line 60
    invoke-virtual {v4}, La1;->b()V

    .line 61
    .line 62
    .line 63
    iget-object v2, v4, La1;->d:Ljava/util/ArrayList;

    .line 64
    .line 65
    invoke-virtual {v2}, Ljava/util/ArrayList;->isEmpty()Z

    .line 66
    .line 67
    .line 68
    move-result v5

    .line 69
    if-nez v5, :cond_2

    .line 70
    .line 71
    const-string v5, "Compose:sideeffects"

    .line 72
    .line 73
    invoke-static {v5}, Landroid/os/Trace;->beginSection(Ljava/lang/String;)V
    :try_end_5
    .catchall {:try_start_5 .. :try_end_5} :catchall_7

    .line 74
    .line 75
    .line 76
    :try_start_6
    invoke-virtual {v2}, Ljava/util/ArrayList;->size()I

    .line 77
    .line 78
    .line 79
    move-result v5

    .line 80
    move v7, v6

    .line 81
    :goto_0
    if-ge v7, v5, :cond_1

    .line 82
    .line 83
    invoke-virtual {v2, v7}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 84
    .line 85
    .line 86
    move-result-object v8

    .line 87
    check-cast v8, Lq1;

    .line 88
    .line 89
    invoke-interface {v8}, Lq1;->e()Ljava/lang/Object;

    .line 90
    .line 91
    .line 92
    add-int/lit8 v7, v7, 0x1

    .line 93
    .line 94
    goto :goto_0

    .line 95
    :cond_1
    invoke-virtual {v2}, Ljava/util/ArrayList;->clear()V
    :try_end_6
    .catchall {:try_start_6 .. :try_end_6} :catchall_0

    .line 96
    .line 97
    .line 98
    :try_start_7
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 99
    .line 100
    .line 101
    goto :goto_2

    .line 102
    :catchall_0
    move-exception v0

    .line 103
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 104
    .line 105
    .line 106
    throw v0

    .line 107
    :goto_1
    move-object/from16 v25, v4

    .line 108
    .line 109
    goto/16 :goto_f

    .line 110
    .line 111
    :cond_2
    :goto_2
    iget-boolean v2, v0, Lb1;->o:Z

    .line 112
    .line 113
    if-eqz v2, :cond_11

    .line 114
    .line 115
    const-string v2, "Compose:unobserve"

    .line 116
    .line 117
    invoke-static {v2}, Landroid/os/Trace;->beginSection(Ljava/lang/String;)V
    :try_end_7
    .catchall {:try_start_7 .. :try_end_7} :catchall_7

    .line 118
    .line 119
    .line 120
    :try_start_8
    iput-boolean v6, v0, Lb1;->o:Z

    .line 121
    .line 122
    iget-object v2, v0, Lb1;->g:Lp5;

    .line 123
    .line 124
    iget-object v2, v2, Lp5;->a:Ljava/lang/Object;

    .line 125
    .line 126
    check-cast v2, Ls3;

    .line 127
    .line 128
    iget-object v5, v2, Ls3;->a:[J

    .line 129
    .line 130
    array-length v7, v5

    .line 131
    add-int/lit8 v7, v7, -0x2

    .line 132
    .line 133
    if-ltz v7, :cond_f

    .line 134
    .line 135
    move v8, v6

    .line 136
    :goto_3
    aget-wide v9, v5, v8

    .line 137
    .line 138
    not-long v11, v9

    .line 139
    const/4 v13, 0x7

    .line 140
    shl-long/2addr v11, v13

    .line 141
    and-long/2addr v11, v9

    .line 142
    const-wide v14, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 143
    .line 144
    .line 145
    .line 146
    .line 147
    and-long/2addr v11, v14

    .line 148
    cmp-long v11, v11, v14

    .line 149
    .line 150
    if-eqz v11, :cond_e

    .line 151
    .line 152
    sub-int v11, v8, v7

    .line 153
    .line 154
    not-int v11, v11

    .line 155
    ushr-int/lit8 v11, v11, 0x1f

    .line 156
    .line 157
    const/16 v12, 0x8

    .line 158
    .line 159
    rsub-int/lit8 v11, v11, 0x8

    .line 160
    .line 161
    move v1, v6

    .line 162
    :goto_4
    if-ge v1, v11, :cond_d

    .line 163
    .line 164
    const-wide/16 v16, 0xff

    .line 165
    .line 166
    and-long v18, v9, v16

    .line 167
    .line 168
    const-wide/16 v20, 0x80

    .line 169
    .line 170
    cmp-long v18, v18, v20

    .line 171
    .line 172
    if-gez v18, :cond_c

    .line 173
    .line 174
    shl-int/lit8 v18, v8, 0x3

    .line 175
    .line 176
    move/from16 v19, v13

    .line 177
    .line 178
    add-int v13, v18, v1

    .line 179
    .line 180
    move-wide/from16 v22, v14

    .line 181
    .line 182
    iget-object v14, v2, Ls3;->b:[Ljava/lang/Object;

    .line 183
    .line 184
    aget-object v14, v14, v13

    .line 185
    .line 186
    iget-object v14, v2, Ls3;->c:[Ljava/lang/Object;

    .line 187
    .line 188
    aget-object v14, v14, v13

    .line 189
    .line 190
    instance-of v15, v14, Lx3;

    .line 191
    .line 192
    if-eqz v15, :cond_9

    .line 193
    .line 194
    check-cast v14, Lx3;

    .line 195
    .line 196
    iget-object v15, v14, Lx3;->b:[Ljava/lang/Object;

    .line 197
    .line 198
    iget-object v6, v14, Lx3;->a:[J

    .line 199
    .line 200
    move/from16 v24, v12

    .line 201
    .line 202
    array-length v12, v6
    :try_end_8
    .catchall {:try_start_8 .. :try_end_8} :catchall_2

    .line 203
    add-int/lit8 v12, v12, -0x2

    .line 204
    .line 205
    if-ltz v12, :cond_7

    .line 206
    .line 207
    move-object/from16 v25, v4

    .line 208
    .line 209
    move-object/from16 v26, v5

    .line 210
    .line 211
    const/4 v0, 0x0

    .line 212
    :goto_5
    :try_start_9
    aget-wide v4, v6, v0

    .line 213
    .line 214
    move-wide/from16 v27, v9

    .line 215
    .line 216
    not-long v9, v4

    .line 217
    shl-long v9, v9, v19

    .line 218
    .line 219
    and-long/2addr v9, v4

    .line 220
    and-long v9, v9, v22

    .line 221
    .line 222
    cmp-long v9, v9, v22

    .line 223
    .line 224
    if-eqz v9, :cond_6

    .line 225
    .line 226
    sub-int v9, v0, v12

    .line 227
    .line 228
    not-int v9, v9

    .line 229
    ushr-int/lit8 v9, v9, 0x1f

    .line 230
    .line 231
    rsub-int/lit8 v9, v9, 0x8

    .line 232
    .line 233
    const/4 v10, 0x0

    .line 234
    :goto_6
    if-ge v10, v9, :cond_5

    .line 235
    .line 236
    and-long v29, v4, v16

    .line 237
    .line 238
    cmp-long v29, v29, v20

    .line 239
    .line 240
    if-gez v29, :cond_3

    .line 241
    .line 242
    shl-int/lit8 v29, v0, 0x3

    .line 243
    .line 244
    move/from16 v30, v1

    .line 245
    .line 246
    add-int v1, v29, v10

    .line 247
    .line 248
    aget-object v29, v15, v1

    .line 249
    .line 250
    check-cast v29, Lo5;

    .line 251
    .line 252
    invoke-virtual/range {v29 .. v29}, Lo5;->a()Z

    .line 253
    .line 254
    .line 255
    move-result v29

    .line 256
    if-nez v29, :cond_4

    .line 257
    .line 258
    invoke-virtual {v14, v1}, Lx3;->j(I)V

    .line 259
    .line 260
    .line 261
    goto :goto_7

    .line 262
    :cond_3
    move/from16 v30, v1

    .line 263
    .line 264
    :cond_4
    :goto_7
    shr-long v4, v4, v24

    .line 265
    .line 266
    add-int/lit8 v10, v10, 0x1

    .line 267
    .line 268
    move/from16 v1, v30

    .line 269
    .line 270
    goto :goto_6

    .line 271
    :cond_5
    move/from16 v30, v1

    .line 272
    .line 273
    move/from16 v1, v24

    .line 274
    .line 275
    if-ne v9, v1, :cond_8

    .line 276
    .line 277
    goto :goto_8

    .line 278
    :cond_6
    move/from16 v30, v1

    .line 279
    .line 280
    :goto_8
    if-eq v0, v12, :cond_8

    .line 281
    .line 282
    add-int/lit8 v0, v0, 0x1

    .line 283
    .line 284
    move-wide/from16 v9, v27

    .line 285
    .line 286
    move/from16 v1, v30

    .line 287
    .line 288
    const/16 v24, 0x8

    .line 289
    .line 290
    goto :goto_5

    .line 291
    :cond_7
    move/from16 v30, v1

    .line 292
    .line 293
    move-object/from16 v25, v4

    .line 294
    .line 295
    move-object/from16 v26, v5

    .line 296
    .line 297
    move-wide/from16 v27, v9

    .line 298
    .line 299
    :cond_8
    invoke-virtual {v14}, Lx3;->g()Z

    .line 300
    .line 301
    .line 302
    move-result v0

    .line 303
    goto :goto_9

    .line 304
    :cond_9
    move/from16 v30, v1

    .line 305
    .line 306
    move-object/from16 v25, v4

    .line 307
    .line 308
    move-object/from16 v26, v5

    .line 309
    .line 310
    move-wide/from16 v27, v9

    .line 311
    .line 312
    invoke-virtual {v14}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 313
    .line 314
    .line 315
    check-cast v14, Lo5;

    .line 316
    .line 317
    invoke-virtual {v14}, Lo5;->a()Z

    .line 318
    .line 319
    .line 320
    move-result v0

    .line 321
    if-nez v0, :cond_a

    .line 322
    .line 323
    const/4 v0, 0x1

    .line 324
    goto :goto_9

    .line 325
    :cond_a
    const/4 v0, 0x0

    .line 326
    :goto_9
    if-eqz v0, :cond_b

    .line 327
    .line 328
    invoke-virtual {v2, v13}, Ls3;->g(I)Ljava/lang/Object;

    .line 329
    .line 330
    .line 331
    :cond_b
    const/16 v1, 0x8

    .line 332
    .line 333
    goto :goto_a

    .line 334
    :cond_c
    move/from16 v30, v1

    .line 335
    .line 336
    move-object/from16 v25, v4

    .line 337
    .line 338
    move-object/from16 v26, v5

    .line 339
    .line 340
    move-wide/from16 v27, v9

    .line 341
    .line 342
    move/from16 v19, v13

    .line 343
    .line 344
    move-wide/from16 v22, v14

    .line 345
    .line 346
    move v1, v12

    .line 347
    :goto_a
    shr-long v9, v27, v1

    .line 348
    .line 349
    add-int/lit8 v0, v30, 0x1

    .line 350
    .line 351
    move v12, v1

    .line 352
    move/from16 v13, v19

    .line 353
    .line 354
    move-wide/from16 v14, v22

    .line 355
    .line 356
    move-object/from16 v4, v25

    .line 357
    .line 358
    move-object/from16 v5, v26

    .line 359
    .line 360
    move v1, v0

    .line 361
    goto/16 :goto_4

    .line 362
    .line 363
    :cond_d
    move-object/from16 v25, v4

    .line 364
    .line 365
    move-object/from16 v26, v5

    .line 366
    .line 367
    move v1, v12

    .line 368
    if-ne v11, v1, :cond_10

    .line 369
    .line 370
    goto :goto_b

    .line 371
    :cond_e
    move-object/from16 v25, v4

    .line 372
    .line 373
    move-object/from16 v26, v5

    .line 374
    .line 375
    :goto_b
    if-eq v8, v7, :cond_10

    .line 376
    .line 377
    add-int/lit8 v8, v8, 0x1

    .line 378
    .line 379
    move-object/from16 v4, v25

    .line 380
    .line 381
    move-object/from16 v5, v26

    .line 382
    .line 383
    const/4 v6, 0x0

    .line 384
    goto/16 :goto_3

    .line 385
    .line 386
    :cond_f
    move-object/from16 v25, v4

    .line 387
    .line 388
    :cond_10
    invoke-virtual/range {p0 .. p0}, Lb1;->g()V
    :try_end_9
    .catchall {:try_start_9 .. :try_end_9} :catchall_1

    .line 389
    .line 390
    .line 391
    :try_start_a
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 392
    .line 393
    .line 394
    goto :goto_d

    .line 395
    :catchall_1
    move-exception v0

    .line 396
    goto :goto_c

    .line 397
    :catchall_2
    move-exception v0

    .line 398
    move-object/from16 v25, v4

    .line 399
    .line 400
    :goto_c
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 401
    .line 402
    .line 403
    throw v0
    :try_end_a
    .catchall {:try_start_a .. :try_end_a} :catchall_6

    .line 404
    :cond_11
    move-object/from16 v25, v4

    .line 405
    .line 406
    :goto_d
    iget-object v0, v3, Ln;->c:Lz4;

    .line 407
    .line 408
    invoke-virtual {v0}, Lz4;->g()Z

    .line 409
    .line 410
    .line 411
    move-result v0

    .line 412
    if-eqz v0, :cond_12

    .line 413
    .line 414
    invoke-virtual/range {v25 .. v25}, La1;->a()V

    .line 415
    .line 416
    .line 417
    :cond_12
    return-void

    .line 418
    :catchall_3
    move-exception v0

    .line 419
    move-object/from16 v25, v4

    .line 420
    .line 421
    const/4 v1, 0x0

    .line 422
    :try_start_b
    invoke-virtual {v5, v1}, Lh6;->e(Z)V

    .line 423
    .line 424
    .line 425
    throw v0
    :try_end_b
    .catchall {:try_start_b .. :try_end_b} :catchall_4

    .line 426
    :catchall_4
    move-exception v0

    .line 427
    goto :goto_e

    .line 428
    :catchall_5
    move-exception v0

    .line 429
    move-object/from16 v25, v4

    .line 430
    .line 431
    :goto_e
    :try_start_c
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 432
    .line 433
    .line 434
    throw v0
    :try_end_c
    .catchall {:try_start_c .. :try_end_c} :catchall_6

    .line 435
    :catchall_6
    move-exception v0

    .line 436
    goto :goto_f

    .line 437
    :catchall_7
    move-exception v0

    .line 438
    goto/16 :goto_1

    .line 439
    .line 440
    :goto_f
    iget-object v1, v3, Ln;->c:Lz4;

    .line 441
    .line 442
    invoke-virtual {v1}, Lz4;->g()Z

    .line 443
    .line 444
    .line 445
    move-result v1

    .line 446
    if-eqz v1, :cond_13

    .line 447
    .line 448
    invoke-virtual/range {v25 .. v25}, La1;->a()V

    .line 449
    .line 450
    .line 451
    :cond_13
    throw v0
.end method

.method public final f()V
    .registers 5

    .line 1
    iget-object v0, p0, Lb1;->d:Ljava/lang/Object;

    .line 2
    .line 3
    monitor-enter v0

    .line 4
    :try_start_0
    iget-object v1, p0, Lb1;->l:Ln;

    .line 5
    .line 6
    iget-object v2, v1, Ln;->c:Lz4;

    .line 7
    .line 8
    iget v2, v2, Lz4;->d:I

    .line 9
    .line 10
    if-eqz v2, :cond_0

    .line 11
    .line 12
    const/4 v2, 0x1

    .line 13
    goto :goto_0

    .line 14
    :cond_0
    const/4 v2, 0x0

    .line 15
    :goto_0
    if-eqz v2, :cond_1

    .line 16
    .line 17
    invoke-virtual {p0, v1}, Lb1;->e(Ln;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 18
    .line 19
    .line 20
    :cond_1
    monitor-exit v0

    .line 21
    return-void

    .line 22
    :catchall_0
    move-exception v1

    .line 23
    :try_start_1
    iget-object v2, p0, Lb1;->e:Lw3;

    .line 24
    .line 25
    iget-object v2, v2, Lw3;->a:Lx3;

    .line 26
    .line 27
    invoke-virtual {v2}, Lx3;->g()Z

    .line 28
    .line 29
    .line 30
    move-result v2

    .line 31
    if-nez v2, :cond_3

    .line 32
    .line 33
    iget-object v2, p0, Lb1;->e:Lw3;

    .line 34
    .line 35
    new-instance v3, Ljava/util/ArrayList;

    .line 36
    .line 37
    new-instance v3, Ljava/util/ArrayList;

    .line 38
    .line 39
    new-instance v3, Ljava/util/ArrayList;

    .line 40
    .line 41
    new-instance v3, Ljava/util/ArrayList;

    .line 42
    .line 43
    iget-object v3, v2, Lw3;->a:Lx3;

    .line 44
    .line 45
    invoke-virtual {v3}, Lx3;->g()Z

    .line 46
    .line 47
    .line 48
    move-result v3

    .line 49
    if-nez v3, :cond_3

    .line 50
    .line 51
    const-string v3, "Compose:abandons"

    .line 52
    .line 53
    invoke-static {v3}, Landroid/os/Trace;->beginSection(Ljava/lang/String;)V
    :try_end_1
    .catch Ljava/lang/Exception; {:try_start_1 .. :try_end_1} :catch_0
    .catchall {:try_start_1 .. :try_end_1} :catchall_2

    .line 54
    .line 55
    .line 56
    :try_start_2
    invoke-virtual {v2}, Lw3;->iterator()Ljava/util/Iterator;

    .line 57
    .line 58
    .line 59
    move-result-object v2

    .line 60
    check-cast v2, Lv3;

    .line 61
    .line 62
    invoke-virtual {v2}, Lv3;->hasNext()Z

    .line 63
    .line 64
    .line 65
    move-result v3
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    .line 66
    if-nez v3, :cond_2

    .line 67
    .line 68
    :try_start_3
    invoke-static {}, Landroid/os/Trace;->endSection()V
    :try_end_3
    .catch Ljava/lang/Exception; {:try_start_3 .. :try_end_3} :catch_0
    .catchall {:try_start_3 .. :try_end_3} :catchall_2

    .line 69
    .line 70
    .line 71
    goto :goto_1

    .line 72
    :cond_2
    :try_start_4
    invoke-virtual {v2}, Lv3;->next()Ljava/lang/Object;

    .line 73
    .line 74
    .line 75
    move-result-object v1

    .line 76
    invoke-static {v1}, Lw0;->a(Ljava/lang/Object;)V

    .line 77
    .line 78
    .line 79
    invoke-virtual {v2}, Lv3;->remove()V

    .line 80
    .line 81
    .line 82
    const/4 v1, 0x0

    .line 83
    throw v1
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_1

    .line 84
    :catchall_1
    move-exception v1

    .line 85
    :try_start_5
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 86
    .line 87
    .line 88
    throw v1

    .line 89
    :cond_3
    :goto_1
    throw v1
    :try_end_5
    .catch Ljava/lang/Exception; {:try_start_5 .. :try_end_5} :catch_0
    .catchall {:try_start_5 .. :try_end_5} :catchall_2

    .line 90
    :catch_0
    move-exception v1

    .line 91
    :try_start_6
    invoke-virtual {p0}, Lb1;->a()V

    .line 92
    .line 93
    .line 94
    throw v1
    :try_end_6
    .catchall {:try_start_6 .. :try_end_6} :catchall_2

    .line 95
    :catchall_2
    move-exception p0

    .line 96
    monitor-exit v0

    .line 97
    throw p0
.end method

.method public final g()V
    .registers 31

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    iget-object v1, v0, Lb1;->j:Lp5;

    .line 4
    .line 5
    iget-object v1, v1, Lp5;->a:Ljava/lang/Object;

    .line 6
    .line 7
    check-cast v1, Ls3;

    .line 8
    .line 9
    iget-object v2, v1, Ls3;->a:[J

    .line 10
    .line 11
    array-length v3, v2

    .line 12
    add-int/lit8 v3, v3, -0x2

    .line 13
    .line 14
    const-wide/16 v6, 0xff

    .line 15
    .line 16
    const/4 v8, 0x7

    .line 17
    const-wide v9, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 18
    .line 19
    .line 20
    .line 21
    .line 22
    const/16 v11, 0x8

    .line 23
    .line 24
    if-ltz v3, :cond_c

    .line 25
    .line 26
    const/4 v13, 0x0

    .line 27
    :goto_0
    aget-wide v14, v2, v13

    .line 28
    .line 29
    const-wide/16 v16, 0x80

    .line 30
    .line 31
    not-long v4, v14

    .line 32
    shl-long/2addr v4, v8

    .line 33
    and-long/2addr v4, v14

    .line 34
    and-long/2addr v4, v9

    .line 35
    cmp-long v4, v4, v9

    .line 36
    .line 37
    if-eqz v4, :cond_b

    .line 38
    .line 39
    sub-int v4, v13, v3

    .line 40
    .line 41
    not-int v4, v4

    .line 42
    ushr-int/lit8 v4, v4, 0x1f

    .line 43
    .line 44
    rsub-int/lit8 v4, v4, 0x8

    .line 45
    .line 46
    const/4 v5, 0x0

    .line 47
    :goto_1
    if-ge v5, v4, :cond_a

    .line 48
    .line 49
    and-long v18, v14, v6

    .line 50
    .line 51
    cmp-long v18, v18, v16

    .line 52
    .line 53
    if-gez v18, :cond_9

    .line 54
    .line 55
    shl-int/lit8 v18, v13, 0x3

    .line 56
    .line 57
    move-wide/from16 v19, v6

    .line 58
    .line 59
    add-int v6, v18, v5

    .line 60
    .line 61
    iget-object v7, v1, Ls3;->b:[Ljava/lang/Object;

    .line 62
    .line 63
    aget-object v7, v7, v6

    .line 64
    .line 65
    iget-object v7, v1, Ls3;->c:[Ljava/lang/Object;

    .line 66
    .line 67
    aget-object v7, v7, v6

    .line 68
    .line 69
    move/from16 v18, v8

    .line 70
    .line 71
    instance-of v8, v7, Lx3;

    .line 72
    .line 73
    if-eqz v8, :cond_8

    .line 74
    .line 75
    check-cast v7, Lx3;

    .line 76
    .line 77
    iget-object v8, v7, Lx3;->b:[Ljava/lang/Object;

    .line 78
    .line 79
    move-wide/from16 v21, v9

    .line 80
    .line 81
    iget-object v9, v7, Lx3;->a:[J

    .line 82
    .line 83
    array-length v10, v9

    .line 84
    add-int/lit8 v10, v10, -0x2

    .line 85
    .line 86
    if-ltz v10, :cond_5

    .line 87
    .line 88
    move/from16 v23, v11

    .line 89
    .line 90
    const/16 v24, 0x0

    .line 91
    .line 92
    :goto_2
    aget-wide v11, v9, v24

    .line 93
    .line 94
    move-object/from16 v25, v8

    .line 95
    .line 96
    move-object/from16 v26, v9

    .line 97
    .line 98
    not-long v8, v11

    .line 99
    shl-long v8, v8, v18

    .line 100
    .line 101
    and-long/2addr v8, v11

    .line 102
    and-long v8, v8, v21

    .line 103
    .line 104
    cmp-long v8, v8, v21

    .line 105
    .line 106
    if-eqz v8, :cond_4

    .line 107
    .line 108
    sub-int v8, v24, v10

    .line 109
    .line 110
    not-int v8, v8

    .line 111
    ushr-int/lit8 v8, v8, 0x1f

    .line 112
    .line 113
    rsub-int/lit8 v8, v8, 0x8

    .line 114
    .line 115
    const/4 v9, 0x0

    .line 116
    :goto_3
    if-ge v9, v8, :cond_3

    .line 117
    .line 118
    and-long v27, v11, v19

    .line 119
    .line 120
    cmp-long v27, v27, v16

    .line 121
    .line 122
    if-gez v27, :cond_1

    .line 123
    .line 124
    shl-int/lit8 v27, v24, 0x3

    .line 125
    .line 126
    move-object/from16 v28, v2

    .line 127
    .line 128
    add-int v2, v27, v9

    .line 129
    .line 130
    aget-object v27, v25, v2

    .line 131
    .line 132
    if-nez v27, :cond_0

    .line 133
    .line 134
    move/from16 v27, v5

    .line 135
    .line 136
    iget-object v5, v0, Lb1;->g:Lp5;

    .line 137
    .line 138
    iget-object v5, v5, Lp5;->a:Ljava/lang/Object;

    .line 139
    .line 140
    check-cast v5, Ls3;

    .line 141
    .line 142
    move/from16 v29, v9

    .line 143
    .line 144
    const/4 v9, 0x0

    .line 145
    invoke-virtual {v5, v9}, Ls3;->a(Ljava/lang/Object;)Z

    .line 146
    .line 147
    .line 148
    move-result v5

    .line 149
    if-nez v5, :cond_2

    .line 150
    .line 151
    invoke-virtual {v7, v2}, Lx3;->j(I)V

    .line 152
    .line 153
    .line 154
    goto :goto_4

    .line 155
    :cond_0
    new-instance v0, Ljava/lang/ClassCastException;

    .line 156
    .line 157
    invoke-direct {v0}, Ljava/lang/ClassCastException;-><init>()V

    .line 158
    .line 159
    .line 160
    throw v0

    .line 161
    :cond_1
    move-object/from16 v28, v2

    .line 162
    .line 163
    move/from16 v27, v5

    .line 164
    .line 165
    move/from16 v29, v9

    .line 166
    .line 167
    :cond_2
    :goto_4
    shr-long v11, v11, v23

    .line 168
    .line 169
    add-int/lit8 v9, v29, 0x1

    .line 170
    .line 171
    move/from16 v5, v27

    .line 172
    .line 173
    move-object/from16 v2, v28

    .line 174
    .line 175
    goto :goto_3

    .line 176
    :cond_3
    move-object/from16 v28, v2

    .line 177
    .line 178
    move/from16 v27, v5

    .line 179
    .line 180
    move/from16 v2, v23

    .line 181
    .line 182
    if-ne v8, v2, :cond_6

    .line 183
    .line 184
    :goto_5
    move/from16 v12, v24

    .line 185
    .line 186
    goto :goto_6

    .line 187
    :cond_4
    move-object/from16 v28, v2

    .line 188
    .line 189
    move/from16 v27, v5

    .line 190
    .line 191
    goto :goto_5

    .line 192
    :goto_6
    if-eq v12, v10, :cond_6

    .line 193
    .line 194
    add-int/lit8 v24, v12, 0x1

    .line 195
    .line 196
    move-object/from16 v8, v25

    .line 197
    .line 198
    move-object/from16 v9, v26

    .line 199
    .line 200
    move/from16 v5, v27

    .line 201
    .line 202
    move-object/from16 v2, v28

    .line 203
    .line 204
    const/16 v23, 0x8

    .line 205
    .line 206
    goto :goto_2

    .line 207
    :cond_5
    move-object/from16 v28, v2

    .line 208
    .line 209
    move/from16 v27, v5

    .line 210
    .line 211
    :cond_6
    invoke-virtual {v7}, Lx3;->g()Z

    .line 212
    .line 213
    .line 214
    move-result v2

    .line 215
    if-eqz v2, :cond_7

    .line 216
    .line 217
    invoke-virtual {v1, v6}, Ls3;->g(I)Ljava/lang/Object;

    .line 218
    .line 219
    .line 220
    :cond_7
    const/16 v2, 0x8

    .line 221
    .line 222
    goto :goto_7

    .line 223
    :cond_8
    invoke-virtual {v7}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 224
    .line 225
    .line 226
    new-instance v0, Ljava/lang/ClassCastException;

    .line 227
    .line 228
    invoke-direct {v0}, Ljava/lang/ClassCastException;-><init>()V

    .line 229
    .line 230
    .line 231
    throw v0

    .line 232
    :cond_9
    move-object/from16 v28, v2

    .line 233
    .line 234
    move/from16 v27, v5

    .line 235
    .line 236
    move-wide/from16 v19, v6

    .line 237
    .line 238
    move/from16 v18, v8

    .line 239
    .line 240
    move-wide/from16 v21, v9

    .line 241
    .line 242
    move v2, v11

    .line 243
    :goto_7
    shr-long/2addr v14, v2

    .line 244
    add-int/lit8 v5, v27, 0x1

    .line 245
    .line 246
    move v11, v2

    .line 247
    move/from16 v8, v18

    .line 248
    .line 249
    move-wide/from16 v6, v19

    .line 250
    .line 251
    move-wide/from16 v9, v21

    .line 252
    .line 253
    move-object/from16 v2, v28

    .line 254
    .line 255
    goto/16 :goto_1

    .line 256
    .line 257
    :cond_a
    move-object/from16 v28, v2

    .line 258
    .line 259
    move-wide/from16 v19, v6

    .line 260
    .line 261
    move/from16 v18, v8

    .line 262
    .line 263
    move-wide/from16 v21, v9

    .line 264
    .line 265
    move v2, v11

    .line 266
    if-ne v4, v2, :cond_d

    .line 267
    .line 268
    goto :goto_8

    .line 269
    :cond_b
    move-object/from16 v28, v2

    .line 270
    .line 271
    move-wide/from16 v19, v6

    .line 272
    .line 273
    move/from16 v18, v8

    .line 274
    .line 275
    move-wide/from16 v21, v9

    .line 276
    .line 277
    :goto_8
    if-eq v13, v3, :cond_d

    .line 278
    .line 279
    add-int/lit8 v13, v13, 0x1

    .line 280
    .line 281
    move/from16 v8, v18

    .line 282
    .line 283
    move-wide/from16 v6, v19

    .line 284
    .line 285
    move-wide/from16 v9, v21

    .line 286
    .line 287
    move-object/from16 v2, v28

    .line 288
    .line 289
    const/16 v11, 0x8

    .line 290
    .line 291
    goto/16 :goto_0

    .line 292
    .line 293
    :cond_c
    move-wide/from16 v19, v6

    .line 294
    .line 295
    move/from16 v18, v8

    .line 296
    .line 297
    move-wide/from16 v21, v9

    .line 298
    .line 299
    const-wide/16 v16, 0x80

    .line 300
    .line 301
    :cond_d
    iget-object v0, v0, Lb1;->i:Lx3;

    .line 302
    .line 303
    invoke-virtual {v0}, Lx3;->h()Z

    .line 304
    .line 305
    .line 306
    move-result v1

    .line 307
    if-eqz v1, :cond_11

    .line 308
    .line 309
    iget-object v1, v0, Lx3;->b:[Ljava/lang/Object;

    .line 310
    .line 311
    iget-object v2, v0, Lx3;->a:[J

    .line 312
    .line 313
    array-length v3, v2

    .line 314
    add-int/lit8 v3, v3, -0x2

    .line 315
    .line 316
    if-ltz v3, :cond_11

    .line 317
    .line 318
    const/4 v4, 0x0

    .line 319
    :goto_9
    aget-wide v5, v2, v4

    .line 320
    .line 321
    not-long v7, v5

    .line 322
    shl-long v7, v7, v18

    .line 323
    .line 324
    and-long/2addr v7, v5

    .line 325
    and-long v7, v7, v21

    .line 326
    .line 327
    cmp-long v7, v7, v21

    .line 328
    .line 329
    if-eqz v7, :cond_10

    .line 330
    .line 331
    sub-int v7, v4, v3

    .line 332
    .line 333
    not-int v7, v7

    .line 334
    ushr-int/lit8 v7, v7, 0x1f

    .line 335
    .line 336
    const/16 v23, 0x8

    .line 337
    .line 338
    rsub-int/lit8 v11, v7, 0x8

    .line 339
    .line 340
    const/4 v7, 0x0

    .line 341
    :goto_a
    if-ge v7, v11, :cond_f

    .line 342
    .line 343
    and-long v8, v5, v19

    .line 344
    .line 345
    cmp-long v8, v8, v16

    .line 346
    .line 347
    if-gez v8, :cond_e

    .line 348
    .line 349
    shl-int/lit8 v8, v4, 0x3

    .line 350
    .line 351
    add-int/2addr v8, v7

    .line 352
    aget-object v9, v1, v8

    .line 353
    .line 354
    check-cast v9, Lo5;

    .line 355
    .line 356
    iget-object v9, v9, Lo5;->g:Ls3;

    .line 357
    .line 358
    if-nez v9, :cond_e

    .line 359
    .line 360
    invoke-virtual {v0, v8}, Lx3;->j(I)V

    .line 361
    .line 362
    .line 363
    :cond_e
    const/16 v8, 0x8

    .line 364
    .line 365
    shr-long/2addr v5, v8

    .line 366
    add-int/lit8 v7, v7, 0x1

    .line 367
    .line 368
    goto :goto_a

    .line 369
    :cond_f
    const/16 v8, 0x8

    .line 370
    .line 371
    if-ne v11, v8, :cond_11

    .line 372
    .line 373
    :cond_10
    if-eq v4, v3, :cond_11

    .line 374
    .line 375
    add-int/lit8 v4, v4, 0x1

    .line 376
    .line 377
    goto :goto_9

    .line 378
    :cond_11
    return-void
.end method

.method public final h()V
    .registers 4

    .line 1
    :try_start_0
    iget-object v0, p0, Lb1;->d:Ljava/lang/Object;

    .line 2
    .line 3
    monitor-enter v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 4
    :try_start_1
    invoke-virtual {p0}, Lb1;->i()V

    .line 5
    .line 6
    .line 7
    iget-object v1, p0, Lb1;->n:Lp5;

    .line 8
    .line 9
    new-instance v2, Lp5;

    .line 10
    .line 11
    invoke-direct {v2}, Lp5;-><init>()V

    .line 12
    .line 13
    .line 14
    iput-object v2, p0, Lb1;->n:Lp5;
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 15
    .line 16
    :try_start_2
    iget-object v2, p0, Lb1;->p:Ld1;

    .line 17
    .line 18
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 19
    .line 20
    .line 21
    iget-object v2, p0, Lb1;->q:Lx0;

    .line 22
    .line 23
    invoke-virtual {v2, v1}, Lx0;->f(Lp5;)V
    :try_end_2
    .catch Ljava/lang/Exception; {:try_start_2 .. :try_end_2} :catch_0
    .catchall {:try_start_2 .. :try_end_2} :catchall_0

    .line 24
    .line 25
    .line 26
    :try_start_3
    monitor-exit v0
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_1

    .line 27
    return-void

    .line 28
    :catch_0
    move-exception v2

    .line 29
    :try_start_4
    iput-object v1, p0, Lb1;->n:Lp5;

    .line 30
    .line 31
    throw v2
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_0

    .line 32
    :catchall_0
    move-exception v1

    .line 33
    :try_start_5
    monitor-exit v0

    .line 34
    throw v1
    :try_end_5
    .catchall {:try_start_5 .. :try_end_5} :catchall_1

    .line 35
    :catchall_1
    move-exception v0

    .line 36
    :try_start_6
    iget-object v1, p0, Lb1;->e:Lw3;

    .line 37
    .line 38
    iget-object v1, v1, Lw3;->a:Lx3;

    .line 39
    .line 40
    invoke-virtual {v1}, Lx3;->g()Z

    .line 41
    .line 42
    .line 43
    move-result v1

    .line 44
    if-nez v1, :cond_1

    .line 45
    .line 46
    iget-object v1, p0, Lb1;->e:Lw3;

    .line 47
    .line 48
    new-instance v2, Ljava/util/ArrayList;

    .line 49
    .line 50
    new-instance v2, Ljava/util/ArrayList;

    .line 51
    .line 52
    new-instance v2, Ljava/util/ArrayList;

    .line 53
    .line 54
    new-instance v2, Ljava/util/ArrayList;

    .line 55
    .line 56
    iget-object v2, v1, Lw3;->a:Lx3;

    .line 57
    .line 58
    invoke-virtual {v2}, Lx3;->g()Z

    .line 59
    .line 60
    .line 61
    move-result v2

    .line 62
    if-nez v2, :cond_1

    .line 63
    .line 64
    const-string v2, "Compose:abandons"

    .line 65
    .line 66
    invoke-static {v2}, Landroid/os/Trace;->beginSection(Ljava/lang/String;)V
    :try_end_6
    .catch Ljava/lang/Exception; {:try_start_6 .. :try_end_6} :catch_1

    .line 67
    .line 68
    .line 69
    :try_start_7
    invoke-virtual {v1}, Lw3;->iterator()Ljava/util/Iterator;

    .line 70
    .line 71
    .line 72
    move-result-object v1

    .line 73
    check-cast v1, Lv3;

    .line 74
    .line 75
    invoke-virtual {v1}, Lv3;->hasNext()Z

    .line 76
    .line 77
    .line 78
    move-result v2
    :try_end_7
    .catchall {:try_start_7 .. :try_end_7} :catchall_2

    .line 79
    if-nez v2, :cond_0

    .line 80
    .line 81
    :try_start_8
    invoke-static {}, Landroid/os/Trace;->endSection()V
    :try_end_8
    .catch Ljava/lang/Exception; {:try_start_8 .. :try_end_8} :catch_1

    .line 82
    .line 83
    .line 84
    goto :goto_0

    .line 85
    :cond_0
    :try_start_9
    invoke-virtual {v1}, Lv3;->next()Ljava/lang/Object;

    .line 86
    .line 87
    .line 88
    move-result-object v0

    .line 89
    invoke-static {v0}, Lw0;->a(Ljava/lang/Object;)V

    .line 90
    .line 91
    .line 92
    invoke-virtual {v1}, Lv3;->remove()V

    .line 93
    .line 94
    .line 95
    const/4 v0, 0x0

    .line 96
    throw v0
    :try_end_9
    .catchall {:try_start_9 .. :try_end_9} :catchall_2

    .line 97
    :catchall_2
    move-exception v0

    .line 98
    :try_start_a
    invoke-static {}, Landroid/os/Trace;->endSection()V

    .line 99
    .line 100
    .line 101
    throw v0

    .line 102
    :cond_1
    :goto_0
    throw v0
    :try_end_a
    .catch Ljava/lang/Exception; {:try_start_a .. :try_end_a} :catch_1

    .line 103
    :catch_1
    move-exception v0

    .line 104
    invoke-virtual {p0}, Lb1;->a()V

    .line 105
    .line 106
    .line 107
    throw v0
.end method

.method public final i()V
    .registers 6

    .line 1
    sget-object v0, Lk7;->a:Ljava/lang/Object;

    .line 2
    .line 3
    iget-object v1, p0, Lb1;->c:Ljava/util/concurrent/atomic/AtomicReference;

    .line 4
    .line 5
    invoke-virtual {v1, v0}, Ljava/util/concurrent/atomic/AtomicReference;->getAndSet(Ljava/lang/Object;)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object v2

    .line 9
    if-eqz v2, :cond_3

    .line 10
    .line 11
    invoke-virtual {v2, v0}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 12
    .line 13
    .line 14
    move-result v0

    .line 15
    const/4 v3, 0x0

    .line 16
    if-nez v0, :cond_2

    .line 17
    .line 18
    instance-of v0, v2, Ljava/util/Set;

    .line 19
    .line 20
    const/4 v4, 0x1

    .line 21
    if-eqz v0, :cond_0

    .line 22
    .line 23
    check-cast v2, Ljava/util/Set;

    .line 24
    .line 25
    invoke-virtual {p0, v2, v4}, Lb1;->c(Ljava/util/Set;Z)V

    .line 26
    .line 27
    .line 28
    return-void

    .line 29
    :cond_0
    instance-of v0, v2, [Ljava/lang/Object;

    .line 30
    .line 31
    if-eqz v0, :cond_1

    .line 32
    .line 33
    check-cast v2, [Ljava/util/Set;

    .line 34
    .line 35
    array-length v0, v2

    .line 36
    const/4 v1, 0x0

    .line 37
    :goto_0
    if-ge v1, v0, :cond_3

    .line 38
    .line 39
    aget-object v3, v2, v1

    .line 40
    .line 41
    invoke-virtual {p0, v3, v4}, Lb1;->c(Ljava/util/Set;Z)V

    .line 42
    .line 43
    .line 44
    add-int/lit8 v1, v1, 0x1

    .line 45
    .line 46
    goto :goto_0

    .line 47
    :cond_1
    new-instance p0, Ljava/lang/StringBuilder;

    .line 48
    .line 49
    const-string v0, "corrupt pendingModifications drain: "

    .line 50
    .line 51
    invoke-direct {p0, v0}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 52
    .line 53
    .line 54
    invoke-virtual {p0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 55
    .line 56
    .line 57
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 58
    .line 59
    .line 60
    move-result-object p0

    .line 61
    invoke-static {p0}, Lm2;->c(Ljava/lang/String;)V

    .line 62
    .line 63
    .line 64
    throw v3

    .line 65
    :cond_2
    const-string p0, "pending composition has not been applied"

    .line 66
    .line 67
    invoke-static {p0}, Lm2;->c(Ljava/lang/String;)V

    .line 68
    .line 69
    .line 70
    throw v3

    .line 71
    :cond_3
    return-void
.end method

.method public final j()V
    .registers 6

    .line 1
    iget-object v0, p0, Lb1;->c:Ljava/util/concurrent/atomic/AtomicReference;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    invoke-virtual {v0, v1}, Ljava/util/concurrent/atomic/AtomicReference;->getAndSet(Ljava/lang/Object;)Ljava/lang/Object;

    .line 5
    .line 6
    .line 7
    move-result-object v2

    .line 8
    sget-object v3, Lk7;->a:Ljava/lang/Object;

    .line 9
    .line 10
    invoke-static {v2, v3}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 11
    .line 12
    .line 13
    move-result v3

    .line 14
    if-nez v3, :cond_3

    .line 15
    .line 16
    instance-of v3, v2, Ljava/util/Set;

    .line 17
    .line 18
    const/4 v4, 0x0

    .line 19
    if-eqz v3, :cond_0

    .line 20
    .line 21
    check-cast v2, Ljava/util/Set;

    .line 22
    .line 23
    invoke-virtual {p0, v2, v4}, Lb1;->c(Ljava/util/Set;Z)V

    .line 24
    .line 25
    .line 26
    return-void

    .line 27
    :cond_0
    instance-of v3, v2, [Ljava/lang/Object;

    .line 28
    .line 29
    if-eqz v3, :cond_1

    .line 30
    .line 31
    check-cast v2, [Ljava/util/Set;

    .line 32
    .line 33
    array-length v0, v2

    .line 34
    move v1, v4

    .line 35
    :goto_0
    if-ge v1, v0, :cond_3

    .line 36
    .line 37
    aget-object v3, v2, v1

    .line 38
    .line 39
    invoke-virtual {p0, v3, v4}, Lb1;->c(Ljava/util/Set;Z)V

    .line 40
    .line 41
    .line 42
    add-int/lit8 v1, v1, 0x1

    .line 43
    .line 44
    goto :goto_0

    .line 45
    :cond_1
    if-nez v2, :cond_2

    .line 46
    .line 47
    const-string p0, "calling recordModificationsOf and applyChanges concurrently is not supported"

    .line 48
    .line 49
    invoke-static {p0}, Lm2;->c(Ljava/lang/String;)V

    .line 50
    .line 51
    .line 52
    throw v1

    .line 53
    :cond_2
    new-instance p0, Ljava/lang/StringBuilder;

    .line 54
    .line 55
    const-string v2, "corrupt pendingModifications drain: "

    .line 56
    .line 57
    invoke-direct {p0, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 58
    .line 59
    .line 60
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 61
    .line 62
    .line 63
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 64
    .line 65
    .line 66
    move-result-object p0

    .line 67
    invoke-static {p0}, Lm2;->c(Ljava/lang/String;)V

    .line 68
    .line 69
    .line 70
    throw v1

    .line 71
    :cond_3
    return-void
.end method

.method public final k(Lo5;Ljava/lang/Object;)I
    .registers 11

    .line 1
    iget v0, p1, Lo5;->a:I

    .line 2
    .line 3
    and-int/lit8 v1, v0, 0x2

    .line 4
    .line 5
    const/4 v2, 0x4

    .line 6
    if-eqz v1, :cond_0

    .line 7
    .line 8
    or-int/2addr v0, v2

    .line 9
    iput v0, p1, Lo5;->a:I

    .line 10
    .line 11
    :cond_0
    iget-object v0, p1, Lo5;->c:Le;

    .line 12
    .line 13
    const/4 v1, 0x1

    .line 14
    if-eqz v0, :cond_b

    .line 15
    .line 16
    iget v3, v0, Le;->a:I

    .line 17
    .line 18
    const/high16 v4, -0x80000000

    .line 19
    .line 20
    if-eq v3, v4, :cond_b

    .line 21
    .line 22
    iget-object v3, p0, Lb1;->f:Lf6;

    .line 23
    .line 24
    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 25
    .line 26
    .line 27
    iget v5, v0, Le;->a:I

    .line 28
    .line 29
    const/4 v6, 0x0

    .line 30
    if-eq v5, v4, :cond_1

    .line 31
    .line 32
    iget-object v4, v3, Lf6;->h:Ljava/util/ArrayList;

    .line 33
    .line 34
    iget v7, v3, Lf6;->b:I

    .line 35
    .line 36
    invoke-static {v4, v5, v7}, Lf;->m(Ljava/util/ArrayList;II)I

    .line 37
    .line 38
    .line 39
    move-result v4

    .line 40
    if-ltz v4, :cond_1

    .line 41
    .line 42
    iget-object v3, v3, Lf6;->h:Ljava/util/ArrayList;

    .line 43
    .line 44
    invoke-virtual {v3, v4}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 45
    .line 46
    .line 47
    move-result-object v3

    .line 48
    invoke-static {v3, v0}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 49
    .line 50
    .line 51
    move-result v0

    .line 52
    if-eqz v0, :cond_1

    .line 53
    .line 54
    move v0, v1

    .line 55
    goto :goto_0

    .line 56
    :cond_1
    move v0, v6

    .line 57
    :goto_0
    if-nez v0, :cond_2

    .line 58
    .line 59
    iget-object p0, p0, Lb1;->d:Ljava/lang/Object;

    .line 60
    .line 61
    monitor-enter p0

    .line 62
    monitor-exit p0

    .line 63
    return v1

    .line 64
    :cond_2
    iget-object v0, p1, Lo5;->d:Lu1;

    .line 65
    .line 66
    if-eqz v0, :cond_b

    .line 67
    .line 68
    iget-object v0, p0, Lb1;->d:Ljava/lang/Object;

    .line 69
    .line 70
    monitor-enter v0

    .line 71
    :try_start_0
    iget-object v3, p0, Lb1;->q:Lx0;

    .line 72
    .line 73
    iget-boolean v4, v3, Lx0;->v:Z

    .line 74
    .line 75
    if-eqz v4, :cond_3

    .line 76
    .line 77
    invoke-virtual {v3, p1}, Lx0;->F(Lo5;)Z

    .line 78
    .line 79
    .line 80
    move-result v3
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 81
    if-eqz v3, :cond_3

    .line 82
    .line 83
    move v3, v1

    .line 84
    goto :goto_1

    .line 85
    :cond_3
    move v3, v6

    .line 86
    :goto_1
    if-eqz v3, :cond_4

    .line 87
    .line 88
    monitor-exit v0

    .line 89
    goto :goto_4

    .line 90
    :cond_4
    :try_start_1
    iget-object v2, p0, Lb1;->p:Ld1;

    .line 91
    .line 92
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 93
    .line 94
    .line 95
    iget-object v2, p0, Lb1;->n:Lp5;

    .line 96
    .line 97
    if-nez p2, :cond_6

    .line 98
    .line 99
    sget-object p2, Ld1;->h:Ld1;

    .line 100
    .line 101
    iget-object v2, v2, Lp5;->a:Ljava/lang/Object;

    .line 102
    .line 103
    check-cast v2, Ls3;

    .line 104
    .line 105
    invoke-virtual {v2, p1}, Ls3;->c(Ljava/lang/Object;)I

    .line 106
    .line 107
    .line 108
    move-result v3

    .line 109
    if-gez v3, :cond_5

    .line 110
    .line 111
    not-int v3, v3

    .line 112
    :cond_5
    iget-object v4, v2, Ls3;->b:[Ljava/lang/Object;

    .line 113
    .line 114
    aput-object p1, v4, v3

    .line 115
    .line 116
    iget-object p1, v2, Ls3;->c:[Ljava/lang/Object;

    .line 117
    .line 118
    aput-object p2, p1, v3

    .line 119
    .line 120
    goto :goto_2

    .line 121
    :cond_6
    sget-object p2, Ld1;->h:Ld1;

    .line 122
    .line 123
    iget-object v2, v2, Lp5;->a:Ljava/lang/Object;

    .line 124
    .line 125
    check-cast v2, Ls3;

    .line 126
    .line 127
    invoke-virtual {v2, p1}, Ls3;->c(Ljava/lang/Object;)I

    .line 128
    .line 129
    .line 130
    move-result v3

    .line 131
    if-gez v3, :cond_7

    .line 132
    .line 133
    not-int v3, v3

    .line 134
    :cond_7
    iget-object v4, v2, Ls3;->b:[Ljava/lang/Object;

    .line 135
    .line 136
    aput-object p1, v4, v3

    .line 137
    .line 138
    iget-object p1, v2, Ls3;->c:[Ljava/lang/Object;

    .line 139
    .line 140
    aput-object p2, p1, v3
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_1

    .line 141
    .line 142
    :goto_2
    monitor-exit v0

    .line 143
    iget-object p1, p0, Lb1;->a:Ls5;

    .line 144
    .line 145
    iget-object p2, p1, Ls5;->b:Ljava/lang/Object;

    .line 146
    .line 147
    monitor-enter p2

    .line 148
    :try_start_2
    iget-object v0, p1, Ls5;->e:Lz3;

    .line 149
    .line 150
    iget v2, v0, Lz3;->b:I

    .line 151
    .line 152
    sub-int/2addr v2, v1

    .line 153
    if-ltz v2, :cond_8

    .line 154
    .line 155
    :goto_3
    iget-object v1, v0, Lz3;->a:[Ljava/lang/Object;

    .line 156
    .line 157
    aget-object v1, v1, v6

    .line 158
    .line 159
    invoke-static {v1, p0}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 160
    .line 161
    .line 162
    move-result v1

    .line 163
    if-nez v1, :cond_9

    .line 164
    .line 165
    if-eq v6, v2, :cond_8

    .line 166
    .line 167
    add-int/lit8 v6, v6, 0x1

    .line 168
    .line 169
    goto :goto_3

    .line 170
    :cond_8
    iget-object v0, p1, Ls5;->e:Lz3;

    .line 171
    .line 172
    invoke-virtual {v0, p0}, Lz3;->a(Ljava/lang/Object;)V

    .line 173
    .line 174
    .line 175
    invoke-virtual {p1}, Ls5;->b()V
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_0

    .line 176
    .line 177
    .line 178
    :cond_9
    monitor-exit p2

    .line 179
    iget-object p0, p0, Lb1;->q:Lx0;

    .line 180
    .line 181
    iget-boolean p0, p0, Lx0;->v:Z

    .line 182
    .line 183
    if-eqz p0, :cond_a

    .line 184
    .line 185
    const/4 v2, 0x3

    .line 186
    goto :goto_4

    .line 187
    :cond_a
    const/4 v2, 0x2

    .line 188
    :goto_4
    return v2

    .line 189
    :catchall_0
    move-exception p0

    .line 190
    monitor-exit p2

    .line 191
    throw p0

    .line 192
    :catchall_1
    move-exception p0

    .line 193
    monitor-exit v0

    .line 194
    throw p0

    .line 195
    :cond_b
    return v1
.end method

.method public final l(Ljava/lang/Object;)V
    .registers 19

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    iget-object v2, v0, Lb1;->g:Lp5;

    .line 6
    .line 7
    iget-object v2, v2, Lp5;->a:Ljava/lang/Object;

    .line 8
    .line 9
    check-cast v2, Ls3;

    .line 10
    .line 11
    invoke-virtual {v2, v1}, Ls3;->d(Ljava/lang/Object;)Ljava/lang/Object;

    .line 12
    .line 13
    .line 14
    move-result-object v2

    .line 15
    if-eqz v2, :cond_4

    .line 16
    .line 17
    instance-of v3, v2, Lx3;

    .line 18
    .line 19
    iget-object v0, v0, Lb1;->m:Lp5;

    .line 20
    .line 21
    const/4 v4, 0x4

    .line 22
    if-eqz v3, :cond_3

    .line 23
    .line 24
    check-cast v2, Lx3;

    .line 25
    .line 26
    iget-object v3, v2, Lx3;->b:[Ljava/lang/Object;

    .line 27
    .line 28
    iget-object v2, v2, Lx3;->a:[J

    .line 29
    .line 30
    array-length v5, v2

    .line 31
    add-int/lit8 v5, v5, -0x2

    .line 32
    .line 33
    if-ltz v5, :cond_4

    .line 34
    .line 35
    const/4 v6, 0x0

    .line 36
    move v7, v6

    .line 37
    :goto_0
    aget-wide v8, v2, v7

    .line 38
    .line 39
    not-long v10, v8

    .line 40
    const/4 v12, 0x7

    .line 41
    shl-long/2addr v10, v12

    .line 42
    and-long/2addr v10, v8

    .line 43
    const-wide v12, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 44
    .line 45
    .line 46
    .line 47
    .line 48
    and-long/2addr v10, v12

    .line 49
    cmp-long v10, v10, v12

    .line 50
    .line 51
    if-eqz v10, :cond_2

    .line 52
    .line 53
    sub-int v10, v7, v5

    .line 54
    .line 55
    not-int v10, v10

    .line 56
    ushr-int/lit8 v10, v10, 0x1f

    .line 57
    .line 58
    const/16 v11, 0x8

    .line 59
    .line 60
    rsub-int/lit8 v10, v10, 0x8

    .line 61
    .line 62
    move v12, v6

    .line 63
    :goto_1
    if-ge v12, v10, :cond_1

    .line 64
    .line 65
    const-wide/16 v13, 0xff

    .line 66
    .line 67
    and-long/2addr v13, v8

    .line 68
    const-wide/16 v15, 0x80

    .line 69
    .line 70
    cmp-long v13, v13, v15

    .line 71
    .line 72
    if-gez v13, :cond_0

    .line 73
    .line 74
    shl-int/lit8 v13, v7, 0x3

    .line 75
    .line 76
    add-int/2addr v13, v12

    .line 77
    aget-object v13, v3, v13

    .line 78
    .line 79
    check-cast v13, Lo5;

    .line 80
    .line 81
    invoke-virtual {v13, v1}, Lo5;->b(Ljava/lang/Object;)I

    .line 82
    .line 83
    .line 84
    move-result v14

    .line 85
    if-ne v14, v4, :cond_0

    .line 86
    .line 87
    invoke-virtual {v0, v13, v1}, Lp5;->a(Lo5;Ljava/lang/Object;)V

    .line 88
    .line 89
    .line 90
    :cond_0
    shr-long/2addr v8, v11

    .line 91
    add-int/lit8 v12, v12, 0x1

    .line 92
    .line 93
    goto :goto_1

    .line 94
    :cond_1
    if-ne v10, v11, :cond_4

    .line 95
    .line 96
    :cond_2
    if-eq v7, v5, :cond_4

    .line 97
    .line 98
    add-int/lit8 v7, v7, 0x1

    .line 99
    .line 100
    goto :goto_0

    .line 101
    :cond_3
    check-cast v2, Lo5;

    .line 102
    .line 103
    invoke-virtual {v2, v1}, Lo5;->b(Ljava/lang/Object;)I

    .line 104
    .line 105
    .line 106
    move-result v3

    .line 107
    if-ne v3, v4, :cond_4

    .line 108
    .line 109
    invoke-virtual {v0, v2, v1}, Lp5;->a(Lo5;Ljava/lang/Object;)V

    .line 110
    .line 111
    .line 112
    :cond_4
    return-void
.end method

.method public final m(Ljava/lang/Object;)V
    .registers 44

    move-object/from16 v0, p0

    move-object/from16 v1, p1

    .line 1
    iget-object v2, v0, Lb1;->q:Lx0;

    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    invoke-virtual {v2}, Lx0;->o()Lo5;

    move-result-object v2

    if-eqz v2, :cond_17

    .line 3
    iget v3, v2, Lo5;->a:I

    const/4 v4, 0x1

    or-int/2addr v3, v4

    .line 4
    iput v3, v2, Lo5;->a:I

    and-int/lit8 v3, v3, 0x20

    if-nez v3, :cond_13

    .line 5
    iget-object v3, v2, Lo5;->f:Lq3;

    const/4 v5, 0x6

    if-nez v3, :cond_0

    .line 6
    new-instance v3, Lq3;

    .line 7
    invoke-direct {v3}, Ljava/lang/Object;-><init>()V

    .line 8
    sget-object v6, Ly5;->a:[J

    iput-object v6, v3, Lq3;->a:[J

    .line 9
    sget-object v6, Lm7;->a:[Ljava/lang/Object;

    iput-object v6, v3, Lq3;->b:[Ljava/lang/Object;

    .line 10
    sget-object v6, Lk2;->a:[I

    .line 11
    iput-object v6, v3, Lq3;->c:[I

    .line 12
    invoke-static {v5}, Ly5;->f(I)I

    move-result v6

    invoke-virtual {v3, v6}, Lq3;->b(I)V

    .line 13
    iput-object v3, v2, Lo5;->f:Lq3;

    .line 14
    :cond_0
    iget v6, v2, Lo5;->e:I

    if-eqz v1, :cond_1

    .line 15
    invoke-virtual {v1}, Ljava/lang/Object;->hashCode()I

    move-result v8

    goto :goto_0

    :cond_1
    const/4 v8, 0x0

    :goto_0
    const v9, -0x3361d2af    # -8.293031E7f

    mul-int/2addr v8, v9

    shl-int/lit8 v10, v8, 0x10

    xor-int/2addr v8, v10

    ushr-int/lit8 v10, v8, 0x7

    and-int/lit8 v8, v8, 0x7f

    .line 16
    iget v11, v3, Lq3;->d:I

    and-int v12, v10, v11

    const/4 v13, 0x0

    .line 17
    :goto_1
    iget-object v14, v3, Lq3;->a:[J

    shr-int/lit8 v15, v12, 0x3

    and-int/lit8 v16, v12, 0x7

    move/from16 v17, v4

    shl-int/lit8 v4, v16, 0x3

    .line 18
    aget-wide v18, v14, v15

    ushr-long v18, v18, v4

    add-int/lit8 v15, v15, 0x1

    aget-wide v15, v14, v15

    rsub-int/lit8 v14, v4, 0x40

    shl-long/2addr v15, v14

    move v14, v5

    move/from16 v20, v6

    int-to-long v5, v4

    neg-long v4, v5

    const/16 v6, 0x3f

    shr-long/2addr v4, v6

    and-long/2addr v15, v4

    or-long v4, v18, v15

    move v6, v14

    int-to-long v14, v8

    const-wide v18, 0x101010101010101L

    mul-long v21, v14, v18

    move/from16 v23, v6

    const/16 v16, 0x0

    xor-long v6, v4, v21

    sub-long v18, v6, v18

    not-long v6, v6

    and-long v18, v18, v6

    const-wide v6, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    and-long v18, v18, v6

    :goto_2
    const-wide/16 v21, 0x0

    cmp-long v24, v18, v21

    move-wide/from16 v25, v6

    if-eqz v24, :cond_2

    .line 19
    invoke-static/range {v18 .. v19}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    move-result v7

    shr-int/lit8 v7, v7, 0x3

    add-int/2addr v7, v12

    and-int/2addr v7, v11

    move/from16 v24, v9

    .line 20
    iget-object v9, v3, Lq3;->b:[Ljava/lang/Object;

    aget-object v9, v9, v7

    invoke-static {v9, v1}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v9

    if-nez v9, :cond_11

    const-wide/16 v6, 0x1

    sub-long v6, v18, v6

    and-long v18, v18, v6

    move/from16 v9, v24

    move-wide/from16 v6, v25

    goto :goto_2

    :cond_2
    move/from16 v24, v9

    not-long v6, v4

    shl-long v6, v6, v23

    and-long/2addr v4, v6

    and-long v4, v4, v25

    cmp-long v4, v4, v21

    const/16 v5, 0x8

    if-eqz v4, :cond_16

    .line 21
    invoke-virtual {v3, v10}, Lq3;->a(I)I

    move-result v4

    .line 22
    iget v6, v3, Lq3;->f:I

    const-wide/16 v11, 0xff

    if-nez v6, :cond_f

    iget-object v6, v3, Lq3;->a:[J

    shr-int/lit8 v13, v4, 0x3

    .line 23
    aget-wide v18, v6, v13

    and-int/lit8 v6, v4, 0x7

    shl-int/lit8 v6, v6, 0x3

    shr-long v18, v18, v6

    and-long v18, v18, v11

    const-wide/16 v21, 0xfe

    cmp-long v6, v18, v21

    if-eqz v6, :cond_f

    .line 24
    iget v4, v3, Lq3;->d:I

    if-le v4, v5, :cond_b

    iget v6, v3, Lq3;->e:I

    move/from16 v18, v5

    int-to-long v5, v6

    const/4 v13, 0x5

    shl-long/2addr v5, v13

    const-wide/16 v25, 0x80

    int-to-long v7, v4

    const-wide/16 v27, 0x19

    mul-long v7, v7, v27

    invoke-static {v5, v6, v7, v8}, Ljava/lang/Long;->compareUnsigned(JJ)I

    move-result v4

    if-gtz v4, :cond_a

    .line 25
    iget-object v4, v3, Lq3;->a:[J

    .line 26
    iget v5, v3, Lq3;->d:I

    .line 27
    iget-object v6, v3, Lq3;->b:[Ljava/lang/Object;

    .line 28
    iget-object v7, v3, Lq3;->c:[I

    .line 29
    invoke-static {v4, v5}, Ly5;->a([JI)V

    move/from16 v8, v16

    const/4 v13, -0x1

    :goto_3
    if-eq v8, v5, :cond_9

    shr-int/lit8 v19, v8, 0x3

    .line 30
    aget-wide v27, v4, v19

    and-int/lit8 v23, v8, 0x7

    shl-int/lit8 v23, v23, 0x3

    shr-long v27, v27, v23

    and-long v27, v27, v11

    cmp-long v29, v27, v25

    if-nez v29, :cond_3

    add-int/lit8 v13, v8, 0x1

    move/from16 v41, v13

    move v13, v8

    move/from16 v8, v41

    goto :goto_3

    :cond_3
    cmp-long v27, v27, v21

    if-eqz v27, :cond_4

    add-int/lit8 v8, v8, 0x1

    goto :goto_3

    .line 31
    :cond_4
    aget-object v27, v6, v8

    if-eqz v27, :cond_5

    .line 32
    invoke-virtual/range {v27 .. v27}, Ljava/lang/Object;->hashCode()I

    move-result v27

    goto :goto_4

    :cond_5
    move/from16 v27, v16

    :goto_4
    mul-int v27, v27, v24

    shl-int/lit8 v28, v27, 0x10

    xor-int v27, v27, v28

    ushr-int/lit8 v9, v27, 0x7

    .line 33
    invoke-virtual {v3, v9}, Lq3;->a(I)I

    move-result v29

    and-int/2addr v9, v5

    sub-int v30, v29, v9

    and-int v30, v30, v5

    move-wide/from16 v31, v11

    .line 34
    div-int/lit8 v11, v30, 0x8

    sub-int v9, v8, v9

    and-int/2addr v9, v5

    .line 35
    div-int/lit8 v9, v9, 0x8

    const-wide v33, 0xffffffffffffffL

    const-wide/high16 v35, -0x8000000000000000L

    if-ne v11, v9, :cond_6

    and-int/lit8 v9, v27, 0x7f

    int-to-long v11, v9

    .line 36
    aget-wide v29, v4, v19

    move-object v9, v6

    move-object/from16 v37, v7

    shl-long v6, v31, v23

    not-long v6, v6

    and-long v29, v29, v6

    shl-long v11, v11, v23

    or-long v29, v29, v11

    aput-wide v29, v4, v19

    .line 37
    array-length v6, v4

    add-int/lit8 v6, v6, -0x1

    .line 38
    aget-wide v11, v4, v16

    and-long v11, v11, v33

    or-long v11, v11, v35

    aput-wide v11, v4, v6

    :goto_5
    add-int/lit8 v8, v8, 0x1

    move-object v6, v9

    move-wide/from16 v11, v31

    move-object/from16 v7, v37

    goto :goto_3

    :cond_6
    move-object v9, v6

    move-object/from16 v37, v7

    shr-int/lit8 v6, v29, 0x3

    .line 39
    aget-wide v11, v4, v6

    and-int/lit8 v7, v29, 0x7

    shl-int/lit8 v7, v7, 0x3

    shr-long v38, v11, v7

    and-long v38, v38, v31

    cmp-long v30, v38, v25

    if-nez v30, :cond_7

    and-int/lit8 v13, v27, 0x7f

    move/from16 v30, v6

    move/from16 v38, v7

    int-to-long v6, v13

    move-wide/from16 v39, v6

    shl-long v6, v31, v38

    not-long v6, v6

    and-long/2addr v11, v6

    shl-long v6, v39, v38

    or-long/2addr v11, v6

    .line 40
    aput-wide v11, v4, v30

    .line 41
    aget-wide v6, v4, v19

    shl-long v11, v31, v23

    not-long v11, v11

    and-long/2addr v6, v11

    shl-long v11, v25, v23

    or-long/2addr v6, v11

    aput-wide v6, v4, v19

    .line 42
    aget-object v6, v9, v8

    aput-object v6, v9, v29

    const/4 v6, 0x0

    .line 43
    aput-object v6, v9, v8

    .line 44
    aget v6, v37, v8

    aput v6, v37, v29

    .line 45
    aput v16, v37, v8

    move v13, v8

    goto :goto_6

    :cond_7
    move/from16 v30, v6

    move/from16 v38, v7

    and-int/lit8 v6, v27, 0x7f

    int-to-long v6, v6

    move-wide/from16 v39, v6

    shl-long v6, v31, v38

    not-long v6, v6

    and-long/2addr v11, v6

    shl-long v6, v39, v38

    or-long/2addr v11, v6

    .line 46
    aput-wide v11, v4, v30

    const/4 v6, -0x1

    if-ne v13, v6, :cond_8

    add-int/lit8 v7, v8, 0x1

    .line 47
    invoke-static {v4, v7, v5}, Ly5;->b([JII)I

    move-result v13

    .line 48
    :cond_8
    aget-object v7, v9, v29

    aput-object v7, v9, v13

    .line 49
    aget-object v7, v9, v8

    aput-object v7, v9, v29

    .line 50
    aget-object v7, v9, v13

    aput-object v7, v9, v8

    .line 51
    aget v7, v37, v29

    aput v7, v37, v13

    .line 52
    aget v7, v37, v8

    aput v7, v37, v29

    .line 53
    aget v7, v37, v13

    aput v7, v37, v8

    add-int/lit8 v8, v8, -0x1

    .line 54
    :goto_6
    array-length v7, v4

    add-int/lit8 v7, v7, -0x1

    .line 55
    aget-wide v11, v4, v16

    and-long v11, v11, v33

    or-long v11, v11, v35

    aput-wide v11, v4, v7

    goto/16 :goto_5

    :cond_9
    move-wide/from16 v31, v11

    .line 56
    iget v4, v3, Lq3;->d:I

    .line 57
    invoke-static {v4}, Ly5;->c(I)I

    move-result v4

    iget v5, v3, Lq3;->e:I

    sub-int/2addr v4, v5

    iput v4, v3, Lq3;->f:I

    goto/16 :goto_c

    :cond_a
    :goto_7
    move-wide/from16 v31, v11

    goto :goto_8

    :cond_b
    const-wide/16 v25, 0x80

    goto :goto_7

    .line 58
    :goto_8
    iget v4, v3, Lq3;->d:I

    invoke-static {v4}, Ly5;->d(I)I

    move-result v4

    .line 59
    iget-object v5, v3, Lq3;->a:[J

    .line 60
    iget-object v7, v3, Lq3;->b:[Ljava/lang/Object;

    .line 61
    iget-object v8, v3, Lq3;->c:[I

    .line 62
    iget v9, v3, Lq3;->d:I

    .line 63
    invoke-virtual {v3, v4}, Lq3;->b(I)V

    .line 64
    iget-object v4, v3, Lq3;->a:[J

    .line 65
    iget-object v11, v3, Lq3;->b:[Ljava/lang/Object;

    .line 66
    iget-object v12, v3, Lq3;->c:[I

    .line 67
    iget v13, v3, Lq3;->d:I

    move/from16 v6, v16

    :goto_9
    if-ge v6, v9, :cond_e

    shr-int/lit8 v18, v6, 0x3

    .line 68
    aget-wide v18, v5, v18

    and-int/lit8 v21, v6, 0x7

    shl-int/lit8 v21, v21, 0x3

    shr-long v18, v18, v21

    and-long v18, v18, v31

    cmp-long v18, v18, v25

    if-gez v18, :cond_d

    .line 69
    aget-object v18, v7, v6

    if-eqz v18, :cond_c

    .line 70
    invoke-virtual/range {v18 .. v18}, Ljava/lang/Object;->hashCode()I

    move-result v19

    goto :goto_a

    :cond_c
    move/from16 v19, v16

    :goto_a
    mul-int v19, v19, v24

    shl-int/lit8 v21, v19, 0x10

    xor-int v19, v19, v21

    move-object/from16 v21, v4

    ushr-int/lit8 v4, v19, 0x7

    .line 71
    invoke-virtual {v3, v4}, Lq3;->a(I)I

    move-result v4

    move/from16 v22, v4

    and-int/lit8 v4, v19, 0x7f

    move-object/from16 v19, v5

    int-to-long v4, v4

    shr-int/lit8 v23, v22, 0x3

    and-int/lit8 v27, v22, 0x7

    shl-int/lit8 v27, v27, 0x3

    .line 72
    aget-wide v29, v21, v23

    move-wide/from16 v33, v4

    shl-long v4, v31, v27

    not-long v4, v4

    and-long v29, v29, v4

    shl-long v4, v33, v27

    or-long v29, v29, v4

    aput-wide v29, v21, v23

    add-int/lit8 v4, v22, -0x7

    and-int/2addr v4, v13

    and-int/lit8 v5, v13, 0x7

    add-int/2addr v4, v5

    shr-int/lit8 v4, v4, 0x3

    .line 73
    aput-wide v29, v21, v4

    .line 74
    aput-object v18, v11, v22

    .line 75
    aget v4, v8, v6

    aput v4, v12, v22

    goto :goto_b

    :cond_d
    move-object/from16 v21, v4

    move-object/from16 v19, v5

    :goto_b
    add-int/lit8 v6, v6, 0x1

    move-object/from16 v5, v19

    move-object/from16 v4, v21

    goto :goto_9

    .line 76
    :cond_e
    :goto_c
    invoke-virtual {v3, v10}, Lq3;->a(I)I

    move-result v4

    goto :goto_d

    :cond_f
    move-wide/from16 v31, v11

    const-wide/16 v25, 0x80

    .line 77
    :goto_d
    iget v5, v3, Lq3;->e:I

    add-int/lit8 v5, v5, 0x1

    iput v5, v3, Lq3;->e:I

    .line 78
    iget v5, v3, Lq3;->f:I

    iget-object v6, v3, Lq3;->a:[J

    shr-int/lit8 v7, v4, 0x3

    .line 79
    aget-wide v8, v6, v7

    and-int/lit8 v10, v4, 0x7

    shl-int/lit8 v10, v10, 0x3

    shr-long v11, v8, v10

    and-long v11, v11, v31

    cmp-long v11, v11, v25

    if-nez v11, :cond_10

    move/from16 v16, v17

    :cond_10
    sub-int v5, v5, v16

    .line 80
    iput v5, v3, Lq3;->f:I

    .line 81
    iget v5, v3, Lq3;->d:I

    shl-long v11, v31, v10

    not-long v11, v11

    and-long/2addr v8, v11

    shl-long/2addr v14, v10

    or-long/2addr v8, v14

    .line 82
    aput-wide v8, v6, v7

    add-int/lit8 v7, v4, -0x7

    and-int/2addr v7, v5

    and-int/lit8 v5, v5, 0x7

    add-int/2addr v7, v5

    shr-int/lit8 v7, v7, 0x3

    .line 83
    aput-wide v8, v6, v7

    not-int v7, v4

    :cond_11
    if-gez v7, :cond_12

    not-int v7, v7

    const/4 v6, -0x1

    goto :goto_e

    .line 84
    :cond_12
    iget-object v4, v3, Lq3;->c:[I

    aget v6, v4, v7

    .line 85
    :goto_e
    iget-object v4, v3, Lq3;->b:[Ljava/lang/Object;

    aput-object v1, v4, v7

    .line 86
    iget-object v3, v3, Lq3;->c:[I

    aput v20, v3, v7

    .line 87
    iget v3, v2, Lo5;->e:I

    if-eq v6, v3, :cond_17

    .line 88
    :cond_13
    instance-of v3, v1, Lc5;

    if-eqz v3, :cond_15

    .line 89
    move-object v3, v1

    check-cast v3, Lc5;

    .line 90
    iget-object v3, v3, Lc5;->a:Lk;

    :cond_14
    invoke-virtual {v3}, Ljava/util/concurrent/atomic/AtomicInteger;->get()I

    move-result v4

    and-int/lit8 v5, v4, 0x1

    if-nez v5, :cond_15

    or-int/lit8 v5, v4, 0x1

    .line 91
    invoke-virtual {v3, v4, v5}, Ljava/util/concurrent/atomic/AtomicInteger;->compareAndSet(II)Z

    move-result v4

    if-eqz v4, :cond_14

    .line 92
    :cond_15
    iget-object v0, v0, Lb1;->g:Lp5;

    invoke-virtual {v0, v2, v1}, Lp5;->a(Lo5;Ljava/lang/Object;)V

    return-void

    :cond_16
    move/from16 v18, v5

    add-int/lit8 v13, v13, 0x8

    add-int/2addr v12, v13

    and-int/2addr v12, v11

    move/from16 v4, v17

    move/from16 v6, v20

    move/from16 v5, v23

    move/from16 v9, v24

    goto/16 :goto_1

    :cond_17
    return-void
.end method
