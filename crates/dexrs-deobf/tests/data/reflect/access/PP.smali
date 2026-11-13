# The access rule of 8.2 (2) for a protected static member of a class that is not public:
# R (another package, a subclass) may call it at run time, but `P.m()` does not compile in R.
.class Lpa/PP;
.super Ljava/lang/Object;

.method protected static m()V
    .registers 0
    return-void
.end method
