.class public abstract Lfx/Methods;
.super Ljava/lang/Object;


# direct methods
.method public constructor <init>(IDZ)V
    .registers 6
    .param p1, "count"    # I
        .annotation runtime Lfx/P;
            name = "first"
        .end annotation
    .end param
    .param p2, "ratio"    # D
    .param p4    # Z
        .annotation runtime Lfx/P;
            name = "third"
        .end annotation
    .end param

    return-void
.end method

.method public static native nat()V
.end method

.method private both()V
    .registers 1

    return-void
.end method

# duplicate method ignored
# .method private both()V
#     .registers 1

#     return-void
# .end method


# virtual methods
# There is both a direct and virtual method with this signature.
# You will need to rename one of these methods, including all references.
.method public both()V
    .registers 1

    return-void
.end method

.method public abstract abs(JLjava/lang/String;)I
.end method
