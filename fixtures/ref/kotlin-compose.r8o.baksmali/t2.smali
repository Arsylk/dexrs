.class public final Lt2;
.super Ly2;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# instance fields
.field public final c:Z


# direct methods
.method public constructor <init>(Lr2;)V
    .registers 7

    .line 1
    invoke-direct {p0}, Ly2;-><init>()V

    .line 2
    .line 3
    .line 4
    sget-boolean v0, Li1;->a:Z

    .line 5
    .line 6
    sget-wide v0, Ly2;->a:J

    .line 7
    .line 8
    sget-object v2, Le4;->a:Le4;

    .line 9
    .line 10
    if-nez p1, :cond_0

    .line 11
    .line 12
    sget-object p1, Lj;->a:Lsun/misc/Unsafe;

    .line 13
    .line 14
    invoke-virtual {p1, p0, v0, v1, v2}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 15
    .line 16
    .line 17
    goto :goto_0

    .line 18
    :cond_0
    invoke-interface {p1}, Lr2;->start()Z

    .line 19
    .line 20
    .line 21
    invoke-interface {p1, p0}, Lr2;->f(Ly2;)Lo;

    .line 22
    .line 23
    .line 24
    move-result-object p1

    .line 25
    sget-object v3, Lj;->a:Lsun/misc/Unsafe;

    .line 26
    .line 27
    invoke-virtual {v3, p0, v0, v1, p1}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 28
    .line 29
    .line 30
    invoke-virtual {p0}, Ly2;->p()Ljava/lang/Object;

    .line 31
    .line 32
    .line 33
    move-result-object v4

    .line 34
    instance-of v4, v4, Lf2;

    .line 35
    .line 36
    if-nez v4, :cond_1

    .line 37
    .line 38
    invoke-interface {p1}, Lk1;->a()V

    .line 39
    .line 40
    .line 41
    invoke-virtual {v3, p0, v0, v1, v2}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 42
    .line 43
    .line 44
    :cond_1
    :goto_0
    sget-object p1, Lj;->a:Lsun/misc/Unsafe;

    .line 45
    .line 46
    invoke-virtual {p1, p0, v0, v1}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 47
    .line 48
    .line 49
    move-result-object p1

    .line 50
    check-cast p1, Lo;

    .line 51
    .line 52
    instance-of v2, p1, Lp;

    .line 53
    .line 54
    const/4 v3, 0x0

    .line 55
    if-eqz v2, :cond_2

    .line 56
    .line 57
    check-cast p1, Lp;

    .line 58
    .line 59
    goto :goto_1

    .line 60
    :cond_2
    move-object p1, v3

    .line 61
    :goto_1
    const/4 v2, 0x0

    .line 62
    if-eqz p1, :cond_5

    .line 63
    .line 64
    invoke-virtual {p1}, Lu2;->l()Ly2;

    .line 65
    .line 66
    .line 67
    move-result-object p1

    .line 68
    :goto_2
    invoke-virtual {p1}, Ly2;->n()Z

    .line 69
    .line 70
    .line 71
    move-result v4

    .line 72
    if-eqz v4, :cond_3

    .line 73
    .line 74
    const/4 v2, 0x1

    .line 75
    goto :goto_4

    .line 76
    :cond_3
    sget-object v4, Lj;->a:Lsun/misc/Unsafe;

    .line 77
    .line 78
    invoke-virtual {v4, p1, v0, v1}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 79
    .line 80
    .line 81
    move-result-object p1

    .line 82
    check-cast p1, Lo;

    .line 83
    .line 84
    instance-of v4, p1, Lp;

    .line 85
    .line 86
    if-eqz v4, :cond_4

    .line 87
    .line 88
    check-cast p1, Lp;

    .line 89
    .line 90
    goto :goto_3

    .line 91
    :cond_4
    move-object p1, v3

    .line 92
    :goto_3
    if-eqz p1, :cond_5

    .line 93
    .line 94
    invoke-virtual {p1}, Lu2;->l()Ly2;

    .line 95
    .line 96
    .line 97
    move-result-object p1

    .line 98
    goto :goto_2

    .line 99
    :cond_5
    :goto_4
    iput-boolean v2, p0, Lt2;->c:Z

    .line 100
    .line 101
    return-void
.end method


# virtual methods
.method public final n()Z
    .registers 1

    .line 1
    iget-boolean p0, p0, Lt2;->c:Z

    .line 2
    .line 3
    return p0
.end method
