.class public abstract synthetic Lq6;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# static fields
.field public static final a:Lk3;


# direct methods
.method static constructor <clinit>()V
    .registers 2

    .line 1
    new-instance v0, Ljava/util/concurrent/atomic/AtomicReference;

    .line 2
    .line 3
    sget-object v1, Lm7;->b:Lh7;

    .line 4
    .line 5
    invoke-direct {v0, v1}, Ljava/util/concurrent/atomic/AtomicReference;-><init>(Ljava/lang/Object;)V

    .line 6
    .line 7
    .line 8
    new-instance v0, Lk3;

    .line 9
    .line 10
    invoke-direct {v0}, Lk3;-><init>()V

    .line 11
    .line 12
    .line 13
    sput-object v0, Lq6;->a:Lk3;

    .line 14
    .line 15
    return-void
.end method
