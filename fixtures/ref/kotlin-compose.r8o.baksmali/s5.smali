.class public final Ls5;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# static fields
.field public static final n:Ljava/util/concurrent/atomic/AtomicReference;


# instance fields
.field public final a:Lm;

.field public final b:Ljava/lang/Object;

.field public final c:Ljava/util/ArrayList;

.field public d:Ljava/util/List;

.field public final e:Lz3;

.field public final f:Ljava/util/ArrayList;

.field public final g:Ljava/util/ArrayList;

.field public final h:Ljava/util/LinkedHashMap;

.field public final i:Ljava/util/LinkedHashMap;

.field public j:Ljava/util/ArrayList;

.field public k:Lp5;

.field public final l:Lv6;

.field public final m:Lt2;


# direct methods
.method static constructor <clinit>()V
    .registers 2

    .line 1
    sget v0, Lk5;->b:I

    .line 2
    .line 3
    new-instance v0, Lv6;

    .line 4
    .line 5
    new-instance v0, Ljava/util/concurrent/atomic/AtomicReference;

    .line 6
    .line 7
    sget-object v1, Ljava/lang/Boolean;->FALSE:Ljava/lang/Boolean;

    .line 8
    .line 9
    invoke-direct {v0, v1}, Ljava/util/concurrent/atomic/AtomicReference;-><init>(Ljava/lang/Object;)V

    .line 10
    .line 11
    .line 12
    sput-object v0, Ls5;->n:Ljava/util/concurrent/atomic/AtomicReference;

    .line 13
    .line 14
    return-void
.end method

.method public constructor <init>()V
    .registers 6

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    new-instance v0, Lm;

    .line 5
    .line 6
    invoke-direct {v0}, Lm;-><init>()V

    .line 7
    .line 8
    .line 9
    iput-object v0, p0, Ls5;->a:Lm;

    .line 10
    .line 11
    new-instance v1, Ljava/lang/Object;

    .line 12
    .line 13
    invoke-direct {v1}, Ljava/lang/Object;-><init>()V

    .line 14
    .line 15
    .line 16
    iput-object v1, p0, Ls5;->b:Ljava/lang/Object;

    .line 17
    .line 18
    new-instance v1, Ljava/util/ArrayList;

    .line 19
    .line 20
    invoke-direct {v1}, Ljava/util/ArrayList;-><init>()V

    .line 21
    .line 22
    .line 23
    iput-object v1, p0, Ls5;->c:Ljava/util/ArrayList;

    .line 24
    .line 25
    new-instance v1, Lx3;

    .line 26
    .line 27
    invoke-direct {v1}, Lx3;-><init>()V

    .line 28
    .line 29
    .line 30
    new-instance v1, Lz3;

    .line 31
    .line 32
    const/16 v2, 0x10

    .line 33
    .line 34
    new-array v2, v2, [Lb1;

    .line 35
    .line 36
    invoke-direct {v1, v2}, Lz3;-><init>([Ljava/lang/Object;)V

    .line 37
    .line 38
    .line 39
    iput-object v1, p0, Ls5;->e:Lz3;

    .line 40
    .line 41
    new-instance v1, Ljava/util/ArrayList;

    .line 42
    .line 43
    invoke-direct {v1}, Ljava/util/ArrayList;-><init>()V

    .line 44
    .line 45
    .line 46
    iput-object v1, p0, Ls5;->f:Ljava/util/ArrayList;

    .line 47
    .line 48
    new-instance v1, Ljava/util/ArrayList;

    .line 49
    .line 50
    invoke-direct {v1}, Ljava/util/ArrayList;-><init>()V

    .line 51
    .line 52
    .line 53
    iput-object v1, p0, Ls5;->g:Ljava/util/ArrayList;

    .line 54
    .line 55
    new-instance v1, Ljava/util/LinkedHashMap;

    .line 56
    .line 57
    invoke-direct {v1}, Ljava/util/LinkedHashMap;-><init>()V

    .line 58
    .line 59
    .line 60
    iput-object v1, p0, Ls5;->h:Ljava/util/LinkedHashMap;

    .line 61
    .line 62
    new-instance v1, Ljava/util/LinkedHashMap;

    .line 63
    .line 64
    invoke-direct {v1}, Ljava/util/LinkedHashMap;-><init>()V

    .line 65
    .line 66
    .line 67
    iput-object v1, p0, Ls5;->i:Ljava/util/LinkedHashMap;

    .line 68
    .line 69
    new-instance v1, Lv6;

    .line 70
    .line 71
    sget-object v2, Lq5;->c:Lq5;

    .line 72
    .line 73
    invoke-direct {v1, v2}, Lv6;-><init>(Ljava/lang/Object;)V

    .line 74
    .line 75
    .line 76
    iput-object v1, p0, Ls5;->l:Lv6;

    .line 77
    .line 78
    new-instance v1, Lt2;

    .line 79
    .line 80
    const/4 v2, 0x0

    .line 81
    invoke-direct {v1, v2}, Lt2;-><init>(Lr2;)V

    .line 82
    .line 83
    .line 84
    new-instance v2, Ly1;

    .line 85
    .line 86
    const/4 v3, 0x1

    .line 87
    invoke-direct {v2, p0, v3}, Ly1;-><init>(Ljava/lang/Object;B)V

    .line 88
    .line 89
    .line 90
    new-instance v4, Lo2;

    .line 91
    .line 92
    invoke-direct {v4, v2}, Lo2;-><init>(Ls1;)V

    .line 93
    .line 94
    .line 95
    invoke-virtual {v1, v3, v4}, Ly2;->r(ZLu2;)Lk1;

    .line 96
    .line 97
    .line 98
    iput-object v1, p0, Ls5;->m:Lt2;

    .line 99
    .line 100
    invoke-static {v0, v1}, Lk7;->e(Lf1;Lg1;)Lg1;

    .line 101
    .line 102
    .line 103
    return-void
.end method

.method public static a(Ly3;)V
    .registers 3

    .line 1
    :try_start_0
    invoke-virtual {p0}, Ly3;->b()Lk7;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    instance-of v0, v0, Li6;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 6
    .line 7
    if-nez v0, :cond_0

    .line 8
    .line 9
    invoke-virtual {p0}, Ly3;->c()V

    .line 10
    .line 11
    .line 12
    return-void

    .line 13
    :cond_0
    :try_start_1
    new-instance v0, Ljava/lang/IllegalStateException;

    .line 14
    .line 15
    const-string v1, "Unsupported concurrent change during composition. A state object was modified by composition as well as being modified outside composition."

    .line 16
    .line 17
    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 18
    .line 19
    .line 20
    throw v0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 21
    :catchall_0
    move-exception v0

    .line 22
    invoke-virtual {p0}, Ly3;->c()V

    .line 23
    .line 24
    .line 25
    throw v0
.end method


# virtual methods
.method public final b()V
    .registers 5

    .line 1
    iget-object v0, p0, Ls5;->l:Lv6;

    .line 2
    .line 3
    invoke-virtual {v0}, Lv6;->a()Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object v1

    .line 7
    check-cast v1, Lq5;

    .line 8
    .line 9
    sget-object v2, Lq5;->b:Lq5;

    .line 10
    .line 11
    invoke-virtual {v1, v2}, Ljava/lang/Enum;->compareTo(Ljava/lang/Enum;)I

    .line 12
    .line 13
    .line 14
    move-result v1

    .line 15
    iget-object v2, p0, Ls5;->e:Lz3;

    .line 16
    .line 17
    if-gtz v1, :cond_0

    .line 18
    .line 19
    iget-object v0, p0, Ls5;->c:Ljava/util/ArrayList;

    .line 20
    .line 21
    invoke-virtual {v0}, Ljava/util/ArrayList;->clear()V

    .line 22
    .line 23
    .line 24
    sget-object v0, Lo1;->a:Lo1;

    .line 25
    .line 26
    iput-object v0, p0, Ls5;->d:Ljava/util/List;

    .line 27
    .line 28
    new-instance v0, Lx3;

    .line 29
    .line 30
    invoke-direct {v0}, Lx3;-><init>()V

    .line 31
    .line 32
    .line 33
    invoke-virtual {v2}, Lz3;->b()V

    .line 34
    .line 35
    .line 36
    iget-object v0, p0, Ls5;->f:Ljava/util/ArrayList;

    .line 37
    .line 38
    invoke-virtual {v0}, Ljava/util/ArrayList;->clear()V

    .line 39
    .line 40
    .line 41
    iget-object v0, p0, Ls5;->g:Ljava/util/ArrayList;

    .line 42
    .line 43
    invoke-virtual {v0}, Ljava/util/ArrayList;->clear()V

    .line 44
    .line 45
    .line 46
    const/4 v0, 0x0

    .line 47
    iput-object v0, p0, Ls5;->j:Ljava/util/ArrayList;

    .line 48
    .line 49
    iput-object v0, p0, Ls5;->k:Lp5;

    .line 50
    .line 51
    return-void

    .line 52
    :cond_0
    iget-object v1, p0, Ls5;->k:Lp5;

    .line 53
    .line 54
    sget-object v3, Lq5;->c:Lq5;

    .line 55
    .line 56
    if-nez v1, :cond_1

    .line 57
    .line 58
    new-instance v1, Lx3;

    .line 59
    .line 60
    invoke-direct {v1}, Lx3;-><init>()V

    .line 61
    .line 62
    .line 63
    invoke-virtual {v2}, Lz3;->b()V

    .line 64
    .line 65
    .line 66
    iget-object p0, p0, Ls5;->a:Lm;

    .line 67
    .line 68
    iget-object p0, p0, Lm;->a:Lk;

    .line 69
    .line 70
    invoke-virtual {p0}, Ljava/util/concurrent/atomic/AtomicInteger;->get()I

    .line 71
    .line 72
    .line 73
    move-result p0

    .line 74
    if-eqz p0, :cond_1

    .line 75
    .line 76
    sget-object v3, Lq5;->d:Lq5;

    .line 77
    .line 78
    :cond_1
    invoke-virtual {v0, v3}, Lv6;->b(Ljava/lang/Object;)V

    .line 79
    .line 80
    .line 81
    return-void
.end method

.method public final c(Lb1;)V
    .registers 5

    .line 1
    iget-object p1, p0, Ls5;->b:Ljava/lang/Object;

    .line 2
    .line 3
    monitor-enter p1

    .line 4
    :try_start_0
    iget-object p0, p0, Ls5;->g:Ljava/util/ArrayList;

    .line 5
    .line 6
    invoke-virtual {p0}, Ljava/util/ArrayList;->size()I

    .line 7
    .line 8
    .line 9
    move-result v0

    .line 10
    const/4 v1, 0x0

    .line 11
    :goto_0
    if-ge v1, v0, :cond_0

    .line 12
    .line 13
    invoke-virtual {p0, v1}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object v2

    .line 17
    check-cast v2, Ll3;

    .line 18
    .line 19
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 20
    .line 21
    .line 22
    add-int/lit8 v1, v1, 0x1

    .line 23
    .line 24
    goto :goto_0

    .line 25
    :cond_0
    monitor-exit p1

    .line 26
    return-void

    .line 27
    :catchall_0
    move-exception p0

    .line 28
    monitor-exit p1

    .line 29
    throw p0
.end method

.method public final d(Ljava/lang/Exception;Lb1;)V
    .registers 6

    .line 1
    sget-object v0, Ls5;->n:Ljava/util/concurrent/atomic/AtomicReference;

    .line 2
    .line 3
    invoke-virtual {v0}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object v0

    .line 7
    check-cast v0, Ljava/lang/Boolean;

    .line 8
    .line 9
    invoke-virtual {v0}, Ljava/lang/Boolean;->booleanValue()Z

    .line 10
    .line 11
    .line 12
    move-result v0

    .line 13
    if-eqz v0, :cond_3

    .line 14
    .line 15
    instance-of v0, p1, Ls0;

    .line 16
    .line 17
    if-nez v0, :cond_3

    .line 18
    .line 19
    iget-object v0, p0, Ls5;->b:Ljava/lang/Object;

    .line 20
    .line 21
    monitor-enter v0

    .line 22
    :try_start_0
    const-string v1, "Error was captured in composition while live edit was enabled."

    .line 23
    .line 24
    sget v2, Ld;->b:I

    .line 25
    .line 26
    const-string v2, "ComposeInternal"

    .line 27
    .line 28
    invoke-static {v2, v1, p1}, Landroid/util/Log;->e(Ljava/lang/String;Ljava/lang/String;Ljava/lang/Throwable;)I

    .line 29
    .line 30
    .line 31
    iget-object v1, p0, Ls5;->f:Ljava/util/ArrayList;

    .line 32
    .line 33
    invoke-virtual {v1}, Ljava/util/ArrayList;->clear()V

    .line 34
    .line 35
    .line 36
    iget-object v1, p0, Ls5;->e:Lz3;

    .line 37
    .line 38
    invoke-virtual {v1}, Lz3;->b()V

    .line 39
    .line 40
    .line 41
    new-instance v1, Lx3;

    .line 42
    .line 43
    invoke-direct {v1}, Lx3;-><init>()V

    .line 44
    .line 45
    .line 46
    iget-object v1, p0, Ls5;->g:Ljava/util/ArrayList;

    .line 47
    .line 48
    invoke-virtual {v1}, Ljava/util/ArrayList;->clear()V

    .line 49
    .line 50
    .line 51
    iget-object v1, p0, Ls5;->h:Ljava/util/LinkedHashMap;

    .line 52
    .line 53
    invoke-virtual {v1}, Ljava/util/LinkedHashMap;->clear()V

    .line 54
    .line 55
    .line 56
    iget-object v1, p0, Ls5;->i:Ljava/util/LinkedHashMap;

    .line 57
    .line 58
    invoke-virtual {v1}, Ljava/util/LinkedHashMap;->clear()V

    .line 59
    .line 60
    .line 61
    new-instance v1, Lp5;

    .line 62
    .line 63
    invoke-direct {v1, p1}, Lp5;-><init>(Ljava/lang/Exception;)V

    .line 64
    .line 65
    .line 66
    iput-object v1, p0, Ls5;->k:Lp5;

    .line 67
    .line 68
    if-eqz p2, :cond_2

    .line 69
    .line 70
    iget-object p1, p0, Ls5;->j:Ljava/util/ArrayList;

    .line 71
    .line 72
    if-nez p1, :cond_0

    .line 73
    .line 74
    new-instance p1, Ljava/util/ArrayList;

    .line 75
    .line 76
    invoke-direct {p1}, Ljava/util/ArrayList;-><init>()V

    .line 77
    .line 78
    .line 79
    iput-object p1, p0, Ls5;->j:Ljava/util/ArrayList;

    .line 80
    .line 81
    :cond_0
    invoke-interface {p1, p2}, Ljava/util/List;->contains(Ljava/lang/Object;)Z

    .line 82
    .line 83
    .line 84
    move-result v1

    .line 85
    if-nez v1, :cond_1

    .line 86
    .line 87
    invoke-interface {p1, p2}, Ljava/util/Collection;->add(Ljava/lang/Object;)Z

    .line 88
    .line 89
    .line 90
    :cond_1
    iget-object p1, p0, Ls5;->c:Ljava/util/ArrayList;

    .line 91
    .line 92
    invoke-virtual {p1, p2}, Ljava/util/ArrayList;->remove(Ljava/lang/Object;)Z

    .line 93
    .line 94
    .line 95
    const/4 p1, 0x0

    .line 96
    iput-object p1, p0, Ls5;->d:Ljava/util/List;

    .line 97
    .line 98
    :cond_2
    invoke-virtual {p0}, Ls5;->b()V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 99
    .line 100
    .line 101
    monitor-exit v0

    .line 102
    return-void

    .line 103
    :catchall_0
    move-exception p0

    .line 104
    monitor-exit v0

    .line 105
    throw p0

    .line 106
    :cond_3
    iget-object p2, p0, Ls5;->b:Ljava/lang/Object;

    .line 107
    .line 108
    monitor-enter p2

    .line 109
    :try_start_1
    iget-object v0, p0, Ls5;->k:Lp5;

    .line 110
    .line 111
    if-nez v0, :cond_4

    .line 112
    .line 113
    new-instance v0, Lp5;

    .line 114
    .line 115
    invoke-direct {v0, p1}, Lp5;-><init>(Ljava/lang/Exception;)V

    .line 116
    .line 117
    .line 118
    iput-object v0, p0, Ls5;->k:Lp5;
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_1

    .line 119
    .line 120
    monitor-exit p2

    .line 121
    throw p1

    .line 122
    :cond_4
    :try_start_2
    iget-object p0, v0, Lp5;->a:Ljava/lang/Object;

    .line 123
    .line 124
    check-cast p0, Ljava/lang/Exception;

    .line 125
    .line 126
    throw p0
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    .line 127
    :catchall_1
    move-exception p0

    .line 128
    monitor-exit p2

    .line 129
    throw p0
.end method
