.class public final Lz1;
.super Le3;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Ls1;


# instance fields
.field public final synthetic b:B

.field public final synthetic c:Ls1;

.field public final synthetic d:Ls1;


# direct methods
.method public constructor <init>(Lr5;Ls1;)V
    .registers 4

    .line 1
    const/4 v0, 0x2

    .line 2
    iput-byte v0, p0, Lz1;->b:B

    .line 3
    .line 4
    iput-object p1, p0, Lz1;->d:Ls1;

    .line 5
    .line 6
    iput-object p2, p0, Lz1;->c:Ls1;

    .line 7
    .line 8
    const/4 p1, 0x1

    .line 9
    invoke-direct {p0, p1}, Le3;-><init>(I)V

    .line 10
    .line 11
    .line 12
    return-void
.end method

.method public synthetic constructor <init>(Lr5;Ls1;B)V
    .registers 4

    .line 13
    iput-byte p3, p0, Lz1;->b:B

    iput-object p1, p0, Lz1;->c:Ls1;

    iput-object p2, p0, Lz1;->d:Ls1;

    const/4 p1, 0x1

    invoke-direct {p0, p1}, Le3;-><init>(I)V

    return-void
.end method


# virtual methods
.method public final g(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    iget-byte v0, p0, Lz1;->b:B

    .line 2
    .line 3
    packed-switch v0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    iget-object v0, p0, Lz1;->d:Ls1;

    .line 7
    .line 8
    check-cast v0, Lr5;

    .line 9
    .line 10
    invoke-virtual {v0, p1}, Lr5;->g(Ljava/lang/Object;)Ljava/lang/Object;

    .line 11
    .line 12
    .line 13
    iget-object p0, p0, Lz1;->c:Ls1;

    .line 14
    .line 15
    invoke-interface {p0, p1}, Ls1;->g(Ljava/lang/Object;)Ljava/lang/Object;

    .line 16
    .line 17
    .line 18
    sget-object p0, Ld1;->k:Ld1;

    .line 19
    .line 20
    return-object p0

    .line 21
    :pswitch_0
    iget-object v0, p0, Lz1;->c:Ls1;

    .line 22
    .line 23
    check-cast v0, Lr5;

    .line 24
    .line 25
    invoke-virtual {v0, p1}, Lr5;->g(Ljava/lang/Object;)Ljava/lang/Object;

    .line 26
    .line 27
    .line 28
    iget-object p0, p0, Lz1;->d:Ls1;

    .line 29
    .line 30
    invoke-interface {p0, p1}, Ls1;->g(Ljava/lang/Object;)Ljava/lang/Object;

    .line 31
    .line 32
    .line 33
    sget-object p0, Ld1;->k:Ld1;

    .line 34
    .line 35
    return-object p0

    .line 36
    :pswitch_1
    check-cast p1, Lm6;

    .line 37
    .line 38
    sget-object v0, Lo6;->b:Ljava/lang/Object;

    .line 39
    .line 40
    monitor-enter v0

    .line 41
    :try_start_0
    sget v1, Lo6;->d:I

    .line 42
    .line 43
    add-int/lit8 v2, v1, 0x1

    .line 44
    .line 45
    sput v2, Lo6;->d:I
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 46
    .line 47
    monitor-exit v0

    .line 48
    iget-object v0, p0, Lz1;->c:Ls1;

    .line 49
    .line 50
    check-cast v0, Lr5;

    .line 51
    .line 52
    iget-object p0, p0, Lz1;->d:Ls1;

    .line 53
    .line 54
    check-cast p0, Lr5;

    .line 55
    .line 56
    new-instance v2, Ly3;

    .line 57
    .line 58
    invoke-direct {v2, v1, p1, v0, p0}, Ly3;-><init>(ILm6;Ls1;Ls1;)V

    .line 59
    .line 60
    .line 61
    return-object v2

    .line 62
    :catchall_0
    move-exception p0

    .line 63
    monitor-exit v0

    .line 64
    throw p0

    .line 65
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
