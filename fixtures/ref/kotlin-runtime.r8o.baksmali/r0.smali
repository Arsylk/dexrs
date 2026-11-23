.class public final Lr0;
.super La1;
.source "r8-map-id-b26b19b476e95be215f0c9f7b2777af314c81f144691c3a22101da79eef04d74"

# interfaces
.implements Lq;


# instance fields
.field public final synthetic e:B

.field public f:Z


# direct methods
.method public synthetic constructor <init>(ILf;B)V
    .registers 4

    .line 1
    iput-byte p3, p0, Lr0;->e:B

    .line 2
    .line 3
    invoke-direct {p0, p1, p2}, La1;-><init>(ILf;)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final e(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    iget-byte v0, p0, Lr0;->e:B

    .line 2
    .line 3
    check-cast p1, Lf;

    .line 4
    .line 5
    packed-switch v0, :pswitch_data_0

    .line 6
    .line 7
    .line 8
    invoke-virtual {p0, p1}, Lr0;->f(Lf;)Lf;

    .line 9
    .line 10
    .line 11
    move-result-object p0

    .line 12
    check-cast p0, Lr0;

    .line 13
    .line 14
    sget-object p1, Lh;->c:Lh;

    .line 15
    .line 16
    invoke-virtual {p0, p1}, Lr0;->g(Ljava/lang/Object;)Ljava/lang/Object;

    .line 17
    .line 18
    .line 19
    move-result-object p0

    .line 20
    return-object p0

    .line 21
    :pswitch_0
    invoke-virtual {p0, p1}, Lr0;->f(Lf;)Lf;

    .line 22
    .line 23
    .line 24
    move-result-object p0

    .line 25
    check-cast p0, Lr0;

    .line 26
    .line 27
    sget-object p1, Lh;->c:Lh;

    .line 28
    .line 29
    invoke-virtual {p0, p1}, Lr0;->g(Ljava/lang/Object;)Ljava/lang/Object;

    .line 30
    .line 31
    .line 32
    move-result-object p0

    .line 33
    return-object p0

    .line 34
    :pswitch_1
    invoke-virtual {p0, p1}, Lr0;->f(Lf;)Lf;

    .line 35
    .line 36
    .line 37
    move-result-object p0

    .line 38
    check-cast p0, Lr0;

    .line 39
    .line 40
    sget-object p1, Lh;->c:Lh;

    .line 41
    .line 42
    invoke-virtual {p0, p1}, Lr0;->g(Ljava/lang/Object;)Ljava/lang/Object;

    .line 43
    .line 44
    .line 45
    move-result-object p0

    .line 46
    return-object p0

    .line 47
    :pswitch_2
    invoke-virtual {p0, p1}, Lr0;->f(Lf;)Lf;

    .line 48
    .line 49
    .line 50
    move-result-object p0

    .line 51
    check-cast p0, Lr0;

    .line 52
    .line 53
    sget-object p1, Lh;->c:Lh;

    .line 54
    .line 55
    invoke-virtual {p0, p1}, Lr0;->g(Ljava/lang/Object;)Ljava/lang/Object;

    .line 56
    .line 57
    .line 58
    move-result-object p0

    .line 59
    return-object p0

    .line 60
    nop

    .line 61
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final f(Lf;)Lf;
    .registers 4

    .line 1
    iget-byte p0, p0, Lr0;->e:B

    .line 2
    .line 3
    packed-switch p0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    new-instance p0, Lr0;

    .line 7
    .line 8
    const/4 v0, 0x1

    .line 9
    const/4 v1, 0x3

    .line 10
    invoke-direct {p0, v0, p1, v1}, Lr0;-><init>(ILf;B)V

    .line 11
    .line 12
    .line 13
    return-object p0

    .line 14
    :pswitch_0
    new-instance p0, Lr0;

    .line 15
    .line 16
    const/4 v0, 0x1

    .line 17
    const/4 v1, 0x2

    .line 18
    invoke-direct {p0, v0, p1, v1}, Lr0;-><init>(ILf;B)V

    .line 19
    .line 20
    .line 21
    return-object p0

    .line 22
    :pswitch_1
    new-instance p0, Lr0;

    .line 23
    .line 24
    const/4 v0, 0x1

    .line 25
    const/4 v1, 0x1

    .line 26
    invoke-direct {p0, v0, p1, v1}, Lr0;-><init>(ILf;B)V

    .line 27
    .line 28
    .line 29
    return-object p0

    .line 30
    :pswitch_2
    new-instance p0, Lr0;

    .line 31
    .line 32
    const/4 v0, 0x1

    .line 33
    const/4 v1, 0x0

    .line 34
    invoke-direct {p0, v0, p1, v1}, Lr0;-><init>(ILf;B)V

    .line 35
    .line 36
    .line 37
    return-object p0

    .line 38
    nop

    .line 39
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final g(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 6

    .line 1
    iget-byte v0, p0, Lr0;->e:B

    .line 2
    .line 3
    const-string v1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 4
    .line 5
    sget-object v2, Lj;->a:Lj;

    .line 6
    .line 7
    const/4 v3, 0x1

    .line 8
    packed-switch v0, :pswitch_data_0

    .line 9
    .line 10
    .line 11
    iget-boolean v0, p0, Lr0;->f:Z

    .line 12
    .line 13
    if-eqz v0, :cond_1

    .line 14
    .line 15
    if-ne v0, v3, :cond_0

    .line 16
    .line 17
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 18
    .line 19
    .line 20
    goto :goto_0

    .line 21
    :cond_0
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 22
    .line 23
    invoke-direct {p0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 24
    .line 25
    .line 26
    throw p0

    .line 27
    :cond_1
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 28
    .line 29
    .line 30
    iput-boolean v3, p0, Lr0;->f:Z

    .line 31
    .line 32
    invoke-static {p0}, Lfx/kotlin/runtime/RuntimeKt;->receiverLambda(Lf;)Ljava/lang/Object;

    .line 33
    .line 34
    .line 35
    move-result-object p1

    .line 36
    if-ne p1, v2, :cond_2

    .line 37
    .line 38
    move-object p1, v2

    .line 39
    :cond_2
    :goto_0
    return-object p1

    .line 40
    :pswitch_0
    iget-boolean v0, p0, Lr0;->f:Z

    .line 41
    .line 42
    if-eqz v0, :cond_4

    .line 43
    .line 44
    if-ne v0, v3, :cond_3

    .line 45
    .line 46
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 47
    .line 48
    .line 49
    goto :goto_1

    .line 50
    :cond_3
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 51
    .line 52
    invoke-direct {p0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 53
    .line 54
    .line 55
    throw p0

    .line 56
    :cond_4
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 57
    .line 58
    .line 59
    iput-boolean v3, p0, Lr0;->f:Z

    .line 60
    .line 61
    invoke-static {p0}, Lfx/kotlin/runtime/RuntimeKt;->lambdaParam(Lf;)Ljava/lang/Object;

    .line 62
    .line 63
    .line 64
    move-result-object p1

    .line 65
    if-ne p1, v2, :cond_5

    .line 66
    .line 67
    move-object p1, v2

    .line 68
    :cond_5
    :goto_1
    return-object p1

    .line 69
    :pswitch_1
    iget-boolean v0, p0, Lr0;->f:Z

    .line 70
    .line 71
    if-eqz v0, :cond_7

    .line 72
    .line 73
    if-ne v0, v3, :cond_6

    .line 74
    .line 75
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 76
    .line 77
    .line 78
    goto :goto_2

    .line 79
    :cond_6
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 80
    .line 81
    invoke-direct {p0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 82
    .line 83
    .line 84
    throw p0

    .line 85
    :cond_7
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 86
    .line 87
    .line 88
    iput-boolean v3, p0, Lr0;->f:Z

    .line 89
    .line 90
    invoke-static {p0}, Lfx/kotlin/runtime/RuntimeKt;->contextName(Lf;)Ljava/lang/Object;

    .line 91
    .line 92
    .line 93
    move-result-object p1

    .line 94
    if-ne p1, v2, :cond_8

    .line 95
    .line 96
    move-object p1, v2

    .line 97
    :cond_8
    :goto_2
    return-object p1

    .line 98
    :pswitch_2
    iget-boolean v0, p0, Lr0;->f:Z

    .line 99
    .line 100
    if-eqz v0, :cond_a

    .line 101
    .line 102
    if-ne v0, v3, :cond_9

    .line 103
    .line 104
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 105
    .line 106
    .line 107
    goto :goto_3

    .line 108
    :cond_9
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 109
    .line 110
    invoke-direct {p0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 111
    .line 112
    .line 113
    throw p0

    .line 114
    :cond_a
    invoke-static {p1}, Lv;->f(Ljava/lang/Object;)V

    .line 115
    .line 116
    .line 117
    iput-boolean v3, p0, Lr0;->f:Z

    .line 118
    .line 119
    invoke-static {p0}, Lfx/kotlin/runtime/RuntimeKt;->retried(Lf;)Ljava/lang/Object;

    .line 120
    .line 121
    .line 122
    move-result-object p1

    .line 123
    if-ne p1, v2, :cond_b

    .line 124
    .line 125
    move-object p1, v2

    .line 126
    :cond_b
    :goto_3
    return-object p1

    .line 127
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
