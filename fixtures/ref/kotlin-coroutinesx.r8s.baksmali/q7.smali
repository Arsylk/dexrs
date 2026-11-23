.class public final synthetic Lq7;
.super Lp5;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Ln5;


# static fields
.field public static final i:Lq7;


# direct methods
.method static constructor <clinit>()V
    .registers 6

    .line 1
    new-instance v0, Lq7;

    .line 2
    .line 3
    const-string v4, "emit(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;"

    .line 4
    .line 5
    const/4 v5, 0x0

    .line 6
    const/4 v1, 0x3

    .line 7
    const-class v2, Lj4;

    .line 8
    .line 9
    const-string v3, "emit"

    .line 10
    .line 11
    invoke-direct/range {v0 .. v5}, Lp5;-><init>(ILjava/lang/Class;Ljava/lang/String;Ljava/lang/String;I)V

    .line 12
    .line 13
    .line 14
    sput-object v0, Lq7;->i:Lq7;

    .line 15
    .line 16
    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    .line 1
    check-cast p1, Lj4;

    .line 2
    .line 3
    check-cast p3, Lf1;

    .line 4
    .line 5
    invoke-interface {p1, p2, p3}, Lj4;->a(Ljava/lang/Object;Lf1;)Ljava/lang/Object;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    return-object p0
.end method
